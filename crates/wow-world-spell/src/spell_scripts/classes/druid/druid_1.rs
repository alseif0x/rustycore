// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Druid `SpellScript` + `AuraScript` implementations (part 1 of 4):
//! `spell_dru_abundance` through `spell_dru_embrace_of_the_dream`
//! (16 `ScriptName` registrations from `spell_druid.cpp:127-624`).

use wow_constants::{PowerType, ShapeShiftForm};
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_EFFECT_HANDLE_REAPPLY, AURA_REMOVE_BY_DEFAULT, SPELL_DRUID_MANGLE,
    SPELL_DRUID_THRASH_BEAR, TRIGGERED_DONT_REPORT_CAST_ERROR, TRIGGERED_IGNORE_CAST_IN_PROGRESS,
    aura_cast_triggered, cast_action, caster_snapshot, handle_base_transformer, health_below_pct,
    is_starfire_spell, is_wrath_spell, roll_chance_i, select_random_targets,
};

// C++ `enum DruidSpells` constants for part 1 (`spell_druid.cpp:39-125`).
const SPELL_DRUID_ABUNDANCE: u32 = 207_383;
const SPELL_DRUID_ABUNDANCE_EFFECT: u32 = 207_640;
const SPELL_DRUID_BRAMBLES_DAMAGE_AURA: u32 = 213_709;
const SPELL_DRUID_BRAMBLES_PASSIVE: u32 = 203_953;
const SPELL_DRUID_BRAMBLES_REFLECT: u32 = 203_958;
const SPELL_DRUID_BRISTLING_FUR_GAIN_RAGE: u32 = 204_031;
const SPELL_DRUID_CULTIVATION: u32 = 200_390;
const SPELL_DRUID_CULTIVATION_HEAL: u32 = 200_389;
const SPELL_DRUID_EARTHWARDEN_AURA: u32 = 203_975;
const SPELL_DRUID_ECLIPSE_DUMMY: u32 = 79_577;
const SPELL_DRUID_ECLIPSE_LUNAR_AURA: u32 = 48_518;
const SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT: u32 = 326_055;
const SPELL_DRUID_ECLIPSE_OOC: u32 = 329_910;
const SPELL_DRUID_ECLIPSE_SOLAR_AURA: u32 = 48_517;
const SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT: u32 = 326_053;
const SPELL_DRUID_EFFLORESCENCE_AURA: u32 = 81_262;
const SPELL_DRUID_EFFLORESCENCE_HEAL: u32 = 81_269;
const SPELL_DRUID_EMBRACE_OF_THE_DREAM_EFFECT: u32 = 392_146;
const SPELL_DRUID_GROWL: u32 = 6_795;
const SPELL_DRUID_PROWL: u32 = 5_215;

/// Default Rejuvenation duration fallback (ms) when refreshing Abundance stack.
const DEFAULT_ABUNDANCE_REFRESH_DURATION_MS: i32 = 12_000;
/// Default internal max Rage (`100` Rage * 10 internal units) for Bristling Fur.
const DEFAULT_MAX_RAGE_INTERNAL: u32 = 1_000;
/// Default `200390` Cultivation `EFFECT_0` target health threshold percentage (`60%`).
const DEFAULT_CULTIVATION_HEALTH_PCT: i32 = 60;
/// Default `79577` Eclipse `EFFECT_0` spell counter stack count (`2` casts).
const DEFAULT_ECLIPSE_SPELL_COUNT: u8 = 2;
/// `spell_dru_eclipse_dummy` `AddEventAtOffset(..., 1s)` delay in milliseconds.
const ECLIPSE_INIT_DELAY_MS: u32 = 1_000;
/// Scratch flag bit marking that `spell_dru_efflorescence` cleared any prior `AreaTrigger`.
const EFFLORESCENCE_REMOVED_OLD_AT_FLAG: u32 = 1 << 0;
/// `spell_dru_efflorescence_heal` smart-heal target cap (`3`).
const EFFLORESCENCE_HEAL_MAX_TARGETS: usize = 3;
/// Default `392124` Embrace of the Dream `EFFECT_2` proc chance (`15%`).
const DEFAULT_EMBRACE_OF_THE_DREAM_CHANCE_PCT: i32 = 15;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_dru_abundance",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_abundance,
        ),
    );
    reg.register_aura_script(
        "spell_dru_barkskin",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_barkskin),
    );
    reg.register_spell_script(
        "spell_dru_berserk",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast, Sh::AfterCast], handle_berserk),
    );
    reg.register_aura_script(
        "spell_dru_brambles",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectAbsorb, Ah::AfterEffectAbsorb],
            handle_brambles,
        ),
    );
    reg.register_aura_script(
        "spell_dru_bristling_fur",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_bristling_fur),
    );
    reg.register_aura_script(
        "spell_dru_cat_form",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_cat_form),
    );
    reg.register_aura_script(
        "spell_dru_cultivation",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_cultivation),
    );
    reg.register_aura_script(
        "spell_dru_dash",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_dash),
    );
    reg.register_aura_script(
        "spell_dru_earthwarden",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_earthwarden),
    );
    reg.register_aura_script(
        "spell_dru_eclipse_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_eclipse_aura),
    );
    reg.register_aura_script(
        "spell_dru_eclipse_dummy",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::AfterEffectApply,
                Ah::AfterEffectRemove,
                Ah::OnProc,
                Ah::OnEnterLeaveCombat,
            ],
            handle_eclipse_dummy,
        ),
    );
    reg.register_aura_script(
        "spell_dru_eclipse_ooc",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_eclipse_ooc),
    );
    reg.register_spell_script(
        "spell_dru_efflorescence",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectLaunch, Sh::AfterCast], handle_efflorescence),
    );
    reg.register_aura_script(
        "spell_dru_efflorescence_dummy",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_efflorescence_dummy),
    );
    reg.register_spell_script(
        "spell_dru_efflorescence_heal",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_efflorescence_heal),
    );
    reg.register_aura_script(
        "spell_dru_embrace_of_the_dream",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_embrace_of_the_dream,
        ),
    );
}

/// 774 / 155777 - Rejuvenation / Rejuvenation (Germination) (`spell_dru_abundance`,
/// `spell_druid.cpp:129-164`).
fn handle_abundance(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster_guid;
    if caster_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let Some(caster) = caster_snapshot(ctx) else {
                return;
            };
            let has_talent = caster.has_aura(SPELL_DRUID_ABUNDANCE);
            let has_effect = caster.has_aura(SPELL_DRUID_ABUNDANCE_EFFECT);
            if !has_talent {
                return;
            }
            if ctx.remove_mode == AURA_EFFECT_HANDLE_REAPPLY {
                if has_effect {
                    let duration_ms = ctx
                        .max_duration_ms
                        .max(ctx.duration_ms)
                        .max(DEFAULT_ABUNDANCE_REFRESH_DURATION_MS);
                    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                        target: caster_guid,
                        spell_id: SPELL_DRUID_ABUNDANCE_EFFECT,
                        caster_filter: None,
                        duration_ms,
                        refresh_max: false,
                    });
                }
            } else {
                aura_cast_triggered(
                    ctx,
                    caster_guid,
                    caster_guid,
                    SPELL_DRUID_ABUNDANCE_EFFECT,
                    None,
                    Some(ctx.spell_id),
                );
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.remove_mode == AURA_EFFECT_HANDLE_REAPPLY {
                return;
            }
            let should_decrement =
                caster_snapshot(ctx).is_none_or(|c| c.has_aura(SPELL_DRUID_ABUNDANCE_EFFECT));
            if should_decrement {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: caster_guid,
                    spell_id: SPELL_DRUID_ABUNDANCE_EFFECT,
                    caster_filter: None,
                    delta: -1,
                });
            }
        }
        _ => {}
    }
}

/// 22812 - Barkskin (`spell_dru_barkskin`, `spell_druid.cpp:193-211`).
fn handle_barkskin(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 2 {
        return;
    }
    if ctx.owner.has_aura(SPELL_DRUID_BRAMBLES_PASSIVE) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            owner_guid,
            owner_guid,
            SPELL_DRUID_BRAMBLES_DAMAGE_AURA,
            None,
            None,
        );
    }
}

/// 50334 - Berserk (`spell_dru_berserk`, `spell_druid.cpp:214-239`).
fn handle_berserk(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::BeforeCast => handle_base_transformer(ctx, hook, false),
        SpellHookKindLikeCpp::AfterCast => {
            let caster_guid = ctx.caster.guid;
            for spell_id in [
                SPELL_DRUID_MANGLE,
                SPELL_DRUID_THRASH_BEAR,
                SPELL_DRUID_GROWL,
            ] {
                ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                    target: caster_guid,
                    spell_id,
                });
            }
        }
        _ => {}
    }
}

/// 203953 - Brambles (`spell_dru_brambles`, `spell_druid.cpp:242-268`).
fn handle_brambles(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectAbsorb => {
            // Prevent removal of the passive absorb aura; keep absorbed amount bounded.
            ctx.prevent_default_action();
            if ctx.amount > 0 {
                let cap = u32::try_from(ctx.amount).unwrap_or(u32::MAX);
                ctx.absorbed_amount = ctx.absorb_damage.min(cap);
            }
        }
        AuraHookKindLikeCpp::AfterEffectAbsorb => {
            let Some(attacker_guid) = ctx
                .target
                .as_ref()
                .map(|attacker| attacker.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            let absorbed = if ctx.absorbed_amount > 0 {
                ctx.absorbed_amount
            } else {
                ctx.absorb_damage
            };
            let bp0 = i32::try_from(absorbed).unwrap_or(i32::MAX);
            let owner_guid = ctx.owner.guid;
            aura_cast_triggered(
                ctx,
                owner_guid,
                attacker_guid,
                SPELL_DRUID_BRAMBLES_REFLECT,
                Some(bp0),
                None,
            );
        }
        _ => {}
    }
}

/// 155835 - Bristling Fur (`spell_dru_bristling_fur`, `spell_druid.cpp:271-294`).
fn handle_bristling_fur(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    if ctx.proc_damage == 0 || ctx.owner.max_health == 0 {
        return;
    }
    let max_rage = if ctx.owner.power_type == PowerType::Rage as u8 && ctx.owner.max_power > 0 {
        ctx.owner.max_power.unsigned_abs()
    } else {
        DEFAULT_MAX_RAGE_INTERNAL
    };
    let rage = (u128::from(max_rage).saturating_mul(u128::from(ctx.proc_damage)))
        / u128::from(ctx.owner.max_health);
    if rage > 0 {
        let bp0 = i32::try_from(rage).unwrap_or(i32::MAX);
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            owner_guid,
            owner_guid,
            SPELL_DRUID_BRISTLING_FUR_GAIN_RAGE,
            Some(bp0),
            None,
        );
    }
}

/// 768 - Cat Form (`spell_dru_cat_form`, `spell_druid.cpp:297-313`).
fn handle_cat_form(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: owner_guid,
        spell_id: SPELL_DRUID_PROWL,
        caster_filter: Some(owner_guid),
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// 774 / 155777 - Cultivation (`spell_dru_cultivation`, `spell_druid.cpp:317-341`).
fn handle_cultivation(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster_guid;
    let has_cultivation = caster_snapshot(ctx).is_some_and(|c| c.has_aura(SPELL_DRUID_CULTIVATION));
    if !has_cultivation {
        return;
    }
    if health_below_pct(&ctx.owner, DEFAULT_CULTIVATION_HEALTH_PCT) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            caster_guid,
            owner_guid,
            SPELL_DRUID_CULTIVATION_HEAL,
            None,
            Some(ctx.spell_id),
        );
    }
}

/// 1850 - Dash (`spell_dru_dash`, `spell_druid.cpp:344-357`).
fn handle_dash(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    if ctx.owner.shapeshift_form != ShapeShiftForm::CatForm as u8 {
        ctx.amount = 0;
    }
}

/// 203974 - Earthwarden (`spell_dru_earthwarden`, `spell_druid.cpp:360-377`).
fn handle_earthwarden(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_DRUID_EARTHWARDEN_AURA,
        None,
        None,
    );
}

/// Shared C++ `spell_dru_eclipse_common::SetSpellCount` (`spell_druid.cpp:379-390`).
fn eclipse_set_spell_count(ctx: &mut AuraScriptCtxLikeCpp, spell_id: u32, count: u8) {
    let owner_guid = ctx.owner.guid;
    if ctx.owner.has_aura(spell_id) {
        let current = i32::from(ctx.owner.aura_stacks(spell_id));
        let delta = i32::from(count) - current;
        if delta != 0 {
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: owner_guid,
                spell_id,
                caster_filter: None,
                delta,
            });
        }
    } else {
        ctx.push_action(ScriptActionLikeCpp::AddAura {
            caster: owner_guid,
            target: owner_guid,
            spell_id,
            duration_ms: None,
            stacks: Some(count),
        });
    }
}

fn eclipse_dummy_configured_count(owner_guid: ObjectGuid) -> u8 {
    get_aura_script_state_like_cpp(owner_guid, SPELL_DRUID_ECLIPSE_DUMMY, owner_guid)
        .map(|st| st.i32_slots[0])
        .filter(|&v| v > 0)
        .map_or(DEFAULT_ECLIPSE_SPELL_COUNT, |v| {
            u8::try_from(v.min(i32::from(u8::MAX))).unwrap_or(DEFAULT_ECLIPSE_SPELL_COUNT)
        })
}

/// 48517 / 48518 - Eclipse (Solar / Lunar) (`spell_dru_eclipse_aura`,
/// `spell_druid.cpp:393-414`).
fn handle_eclipse_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.has_aura(SPELL_DRUID_ECLIPSE_DUMMY) {
        return;
    }
    let next_cnt_spell = if ctx.spell_id == SPELL_DRUID_ECLIPSE_SOLAR_AURA {
        SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT
    } else {
        SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT
    };
    let count = eclipse_dummy_configured_count(ctx.owner.guid);
    eclipse_set_spell_count(ctx, next_cnt_spell, count);
}

fn eclipse_on_spell_cast(
    ctx: &mut AuraScriptCtxLikeCpp,
    cnt_spell_id: u32,
    other_cnt_spell_id: u32,
    eclipse_aura_spell_id: u32,
) {
    let remaining = ctx.owner.aura_stacks(cnt_spell_id);
    if remaining == 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if remaining > 1 {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: owner_guid,
            spell_id: cnt_spell_id,
            caster_filter: None,
            delta: -1,
        });
    } else {
        aura_cast_triggered(
            ctx,
            owner_guid,
            owner_guid,
            eclipse_aura_spell_id,
            None,
            None,
        );
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: cnt_spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: other_cnt_spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// 79577 - Eclipse (`spell_dru_eclipse_dummy`, `spell_druid.cpp:417-503`).
fn handle_eclipse_dummy(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply if ctx.effect_index == 0 => {
            let count = if ctx.amount > 0 {
                ctx.amount
            } else {
                i32::from(DEFAULT_ECLIPSE_SPELL_COUNT)
            };
            with_aura_script_state_mut_like_cpp(
                owner_guid,
                SPELL_DRUID_ECLIPSE_DUMMY,
                owner_guid,
                |st| {
                    st.i32_slots[0] = count;
                },
            );
            // Mirrors C++ `InitializeEclipseCountersEvent` at `1s` offset.
            for counter_spell in [
                SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT,
                SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT,
            ] {
                ctx.push_action(ScriptActionLikeCpp::ScheduleDelayedEvent {
                    owner_guid,
                    delay_ms: ECLIPSE_INIT_DELAY_MS,
                    event: DelayedScriptEventLikeCpp::InitializeEclipseCounters {
                        caster_guid: owner_guid,
                        spell_id: counter_spell,
                    },
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 0 => {
            cleanup_aura_state_like_cpp(owner_guid, SPELL_DRUID_ECLIPSE_DUMMY, owner_guid);
            for counter_spell in [
                SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT,
                SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT,
            ] {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: counter_spell,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        AuraHookKindLikeCpp::OnProc => {
            if is_starfire_spell(ctx.proc_spell_id) {
                eclipse_on_spell_cast(
                    ctx,
                    SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT,
                    SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT,
                    SPELL_DRUID_ECLIPSE_SOLAR_AURA,
                );
            } else if is_wrath_spell(ctx.proc_spell_id) {
                eclipse_on_spell_cast(
                    ctx,
                    SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT,
                    SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT,
                    SPELL_DRUID_ECLIPSE_LUNAR_AURA,
                );
            }
        }
        AuraHookKindLikeCpp::OnEnterLeaveCombat => {
            if !ctx.entering_combat {
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    SPELL_DRUID_ECLIPSE_OOC,
                    None,
                    None,
                );
            }
        }
        _ => {}
    }
}

/// 329910 - Eclipse out of combat (`spell_dru_eclipse_ooc`, `spell_druid.cpp:506-532`).
fn handle_eclipse_ooc(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    if !ctx.owner.has_aura(SPELL_DRUID_ECLIPSE_DUMMY) {
        return;
    }
    if !ctx.owner.is_in_combat
        && (!ctx.owner.has_aura(SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT)
            || !ctx.owner.has_aura(SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT))
    {
        let count = eclipse_dummy_configured_count(ctx.owner.guid);
        eclipse_set_spell_count(ctx, SPELL_DRUID_ECLIPSE_SOLAR_SPELL_CNT, count);
        eclipse_set_spell_count(ctx, SPELL_DRUID_ECLIPSE_LUNAR_SPELL_CNT, count);
    }
}

/// 145205 - Efflorescence (`spell_dru_efflorescence`, `spell_druid.cpp:535-556`).
fn handle_efflorescence(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectLaunch if ctx.effect_index == 2 => {
            let caster_guid = ctx.caster.guid;
            ctx.state.flag_bits |= EFFLORESCENCE_REMOVED_OLD_AT_FLAG;
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: caster_guid,
                spell_id: ctx.spell_id,
                caster_filter: Some(caster_guid),
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        SpellHookKindLikeCpp::AfterCast => {
            let caster_guid = ctx.caster.guid;
            if !ctx.target_list.is_empty() {
                let summons = ctx.target_list.clone();
                for summon_guid in summons {
                    if !summon_guid.is_empty() {
                        ctx.push_action(cast_action(
                            summon_guid,
                            summon_guid,
                            SPELL_DRUID_EFFLORESCENCE_AURA,
                            TRIGGERED_FULL_MASK_LIKE_CPP,
                            None,
                            Some(caster_guid),
                            None,
                        ));
                    }
                }
            } else if let Some(summon_guid) = ctx
                .state
                .guid_slot
                .or_else(|| ctx.target.as_ref().map(|t| t.guid))
                .filter(|g| !g.is_empty())
            {
                ctx.push_action(cast_action(
                    summon_guid,
                    summon_guid,
                    SPELL_DRUID_EFFLORESCENCE_AURA,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                    None,
                    Some(caster_guid),
                    None,
                ));
            }
        }
        _ => {}
    }
}

/// 81262 - Efflorescence (Dummy) (`spell_dru_efflorescence_dummy`,
/// `spell_druid.cpp:559-580`).
fn handle_efflorescence_dummy(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let summoner_guid = if ctx.caster_guid.is_empty() {
        let Some(owner_guid) = ctx
            .target
            .as_ref()
            .map(|s| s.guid)
            .filter(|g| !g.is_empty())
        else {
            return;
        };
        owner_guid
    } else {
        ctx.caster_guid
    };
    let target_guid = ctx.owner.guid;
    ctx.push_action(cast_action(
        summoner_guid,
        target_guid,
        SPELL_DRUID_EFFLORESCENCE_HEAL,
        TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
        None,
    ));
}

/// 81269 - Efflorescence (Heal) (`spell_dru_efflorescence_heal`,
/// `spell_druid.cpp:583-595`).
fn handle_efflorescence_heal(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    select_random_targets(&mut ctx.target_list, EFFLORESCENCE_HEAL_MAX_TARGETS);
}

/// 392124 - Embrace of the Dream (`spell_dru_embrace_of_the_dream`,
/// `spell_druid.cpp:598-624`).
fn handle_embrace_of_the_dream(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            let chance = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_EMBRACE_OF_THE_DREAM_CHANCE_PCT
            };
            if !roll_chance_i(chance) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let owner_guid = ctx.owner.guid;
            ctx.push_action(cast_action(
                owner_guid,
                owner_guid,
                SPELL_DRUID_EMBRACE_OF_THE_DREAM_EFFECT,
                TRIGGERED_IGNORE_CAST_IN_PROGRESS | TRIGGERED_DONT_REPORT_CAST_ERROR,
                None,
                None,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}
