// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part A2 of A1..A3):
//! `spell_pri_divine_image` through `spell_pri_halo_shadow` (`12` `ScriptName`s).

use rand::Rng;
use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::priest_a1::{
    ATONEMENT_BASE_DURATION_MS, AURA_REMOVE_BY_DEFAULT, SPELL_PRIEST_ATONEMENT_EFFECT,
    SPELL_PRIEST_MINDGAMES, SPELL_PRIEST_MINDGAMES_VENTHYR, SPELL_PRIEST_POWER_WORD_SHIELD,
    SPELL_PRIEST_PRAYER_OF_MENDING_AURA, SPELL_PRIEST_RENEW, SPELL_PRIEST_SHADOW_WORD_DEATH,
    SPELL_PRIEST_SHADOW_WORD_PAIN, SPELL_PRIEST_SMITE, SPELL_PRIEST_TRINITY,
    SPELL_PRIEST_TRINITY_EFFECT, TRIGGERED_DONT_REPORT_CAST_ERROR,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS, add_pct_i32, calculate_pct_i32, cast_action,
    count_pct_from_max_health_i32, effective_self_caster, roll_chance_i32,
};

// C++ `TriggerCastFlags::TRIGGERED_DISALLOW_PROC_EVENTS` (`SpellDefines.h:254`).
const TRIGGERED_DISALLOW_PROC_EVENTS: u32 = 0x0000_1000;
// C++ `AuraRemoveMode::AURA_REMOVE_BY_ENEMY_SPELL` (`SpellAuraDefines.h:69`).
const AURA_REMOVE_BY_ENEMY_SPELL: u8 = 4;

// C++ `enum PriestSpells` & `enum PriestSummons` (`spell_priest.cpp:42-186`).
const SPELL_PRIEST_BLESSED_LIGHT: u32 = 196_813;
const SPELL_PRIEST_CIRCLE_OF_HEALING: u32 = 204_883;
const SPELL_PRIEST_DAZZLING_LIGHT: u32 = 196_810;
const SPELL_PRIEST_DIVINE_HYMN_HEAL: u32 = 64_844;
const SPELL_PRIEST_DIVINE_IMAGE_SUMMON: u32 = 392_990;
const SPELL_PRIEST_DIVINE_IMAGE_EMPOWER: u32 = 409_387;
const SPELL_PRIEST_DIVINE_IMAGE_EMPOWER_STACK: u32 = 405_963;
const SPELL_PRIEST_DIVINE_SERVICE: u32 = 391_233;
const SPELL_PRIEST_DIVINE_STAR_HOLY_HEAL: u32 = 110_745;
const SPELL_PRIEST_EMPOWERED_RENEW_HEAL: u32 = 391_359;
const SPELL_PRIEST_EPIPHANY_HIGHLIGHT: u32 = 414_556;
const SPELL_PRIEST_FLASH_HEAL: u32 = 2_061;
const SPELL_PRIEST_GREATER_HEAL: u32 = 289_666;
const SPELL_PRIEST_FOCUSED_MENDING: u32 = 372_354;
const SPELL_PRIEST_GUARDIAN_SPIRIT_HEAL: u32 = 48_153;
const SPELL_PRIEST_HALO_HOLY: u32 = 120_517;
const SPELL_PRIEST_HEAL: u32 = 2_060;
const SPELL_PRIEST_HEALING_LIGHT: u32 = 196_809;
const SPELL_PRIEST_HOLY_FIRE: u32 = 14_914;
const SPELL_PRIEST_HOLY_NOVA: u32 = 132_157;
const SPELL_PRIEST_HOLY_WORD_CHASTISE: u32 = 88_625;
const SPELL_PRIEST_HOLY_WORD_SALVATION: u32 = 265_202;
const SPELL_PRIEST_HOLY_WORD_SANCTIFY: u32 = 34_861;
const SPELL_PRIEST_HOLY_WORD_SERENITY: u32 = 2_050;
const SPELL_PRIEST_LIGHT_ERUPTION: u32 = 196_812;
const SPELL_PRIEST_POWER_WORD_LIFE: u32 = 373_481;
const SPELL_PRIEST_PRAYER_OF_HEALING: u32 = 596;
const SPELL_PRIEST_PRAYER_OF_MENDING: u32 = 33_076;
const SPELL_PRIEST_PRAYER_OF_MENDING_HEAL: u32 = 33_110;
const SPELL_PRIEST_SEARING_LIGHT: u32 = 196_811;
const SPELL_PRIEST_TRANQUIL_LIGHT: u32 = 196_816;

const NPC_PRIEST_DIVINE_IMAGE: u32 = 198_236;

/// Distance threshold (`15.0` yards) above which Divine Image teleports near its owner.
const DIVINE_IMAGE_TELEPORT_RANGE: f32 = 15.0;
/// Default stack duration (`15s`) for `405963` / `409387` when `max_duration_ms == 0`.
const DIVINE_IMAGE_DEFAULT_DURATION_MS: i32 = 15_000;
/// Default `391233` `EFFECT_0` Divine Service healing bonus per Prayer of Mending stack (`4%`).
const DEFAULT_DIVINE_SERVICE_PCT_PER_STACK: i32 = 4;
/// Estimated Renew total periodic heal scaling (`160%` spell power across 5 ticks).
const RENEW_ESTIMATED_SP_PCT: i32 = 160;
/// Default `391339` `EFFECT_0` Empowered Renew instant heal percentage (`10%`).
const DEFAULT_EMPOWERED_RENEW_PCT: i32 = 10;
/// Default `246287` `EFFECT_0` Evangelism Atonement extension (`6` seconds).
const EVANGELISM_DEFAULT_EXTEND_SECS: i32 = 6;
/// Scratch / aura flag bit signalling a Focused Mending empowered Prayer of Mending heal.
const FOCUSED_MENDING_EMPOWERED_BIT: u32 = 1 << 0;
/// Default `372354` `EFFECT_0` Focused Mending healing bonus (`45%`).
const DEFAULT_FOCUSED_MENDING_PCT: i32 = 45;
/// Default `47788` `EFFECT_1` Guardian Spirit lethal-save heal percentage (`40%`).
const DEFAULT_GUARDIAN_SPIRIT_HEAL_PCT: i32 = 40;

pub(super) fn register_a2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_pri_divine_image",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_divine_image),
    );
    reg.register_aura_script(
        "spell_pri_divine_image_spell_triggered",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_divine_image_spell_triggered,
        ),
    );
    reg.register_aura_script(
        "spell_pri_divine_image_stack_timer",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::AfterEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_divine_image_stack_timer,
        ),
    );
    reg.register_spell_script(
        "spell_pri_divine_service",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcHealing], handle_divine_service),
    );
    reg.register_spell_script(
        "spell_pri_divine_star_shadow",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_divine_star_shadow),
    );
    reg.register_aura_script(
        "spell_pri_empowered_renew",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_empowered_renew),
    );
    reg.register_aura_script(
        "spell_pri_epiphany",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc, Ah::OnEffectProc], handle_epiphany),
    );
    reg.register_spell_script(
        "spell_pri_essence_devourer_heal",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_essence_devourer_heal),
    );
    reg.register_spell_script(
        "spell_pri_evangelism",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_evangelism),
    );
    reg.register_spell_script(
        "spell_pri_focused_mending",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcHealing], handle_focused_mending),
    );
    reg.register_aura_script(
        "spell_pri_guardian_spirit",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::OnEffectAbsorb,
                Ah::AfterEffectRemove,
            ],
            handle_guardian_spirit,
        ),
    );
    reg.register_spell_script(
        "spell_pri_halo_shadow",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_halo_shadow),
    );
}

/// C++ `DivineImageHelpers::GetSummon` (`spell_priest.cpp:596-603`).
fn find_divine_image_summon(ctx: &AuraScriptCtxLikeCpp) -> Option<ObjectGuid> {
    if let Some(pet_guid) = ctx
        .owner
        .pet_guid
        .filter(|guid| !guid.is_empty() && guid.entry() == NPC_PRIEST_DIVINE_IMAGE)
    {
        return Some(pet_guid);
    }
    ctx.target
        .as_ref()
        .filter(|snap| !snap.guid.is_empty() && snap.entry == NPC_PRIEST_DIVINE_IMAGE)
        .map(|snap| snap.guid)
}

/// Exact C++ `DivineImageHelpers::GetSpellToCast` (`spell_priest.cpp:605-644`).
const fn divine_image_spell_to_cast(spell_id: u32) -> Option<u32> {
    match spell_id {
        SPELL_PRIEST_RENEW => Some(SPELL_PRIEST_TRANQUIL_LIGHT),
        SPELL_PRIEST_POWER_WORD_SHIELD
        | SPELL_PRIEST_POWER_WORD_LIFE
        | SPELL_PRIEST_FLASH_HEAL
        | SPELL_PRIEST_HEAL
        | SPELL_PRIEST_GREATER_HEAL
        | SPELL_PRIEST_HOLY_WORD_SERENITY => Some(SPELL_PRIEST_HEALING_LIGHT),
        SPELL_PRIEST_PRAYER_OF_MENDING | SPELL_PRIEST_PRAYER_OF_MENDING_HEAL => {
            Some(SPELL_PRIEST_BLESSED_LIGHT)
        }
        SPELL_PRIEST_PRAYER_OF_HEALING
        | SPELL_PRIEST_CIRCLE_OF_HEALING
        | SPELL_PRIEST_HALO_HOLY
        | SPELL_PRIEST_DIVINE_STAR_HOLY_HEAL
        | SPELL_PRIEST_DIVINE_HYMN_HEAL
        | SPELL_PRIEST_HOLY_WORD_SANCTIFY
        | SPELL_PRIEST_HOLY_WORD_SALVATION => Some(SPELL_PRIEST_DAZZLING_LIGHT),
        SPELL_PRIEST_SHADOW_WORD_PAIN
        | SPELL_PRIEST_SMITE
        | SPELL_PRIEST_HOLY_FIRE
        | SPELL_PRIEST_SHADOW_WORD_DEATH
        | SPELL_PRIEST_HOLY_WORD_CHASTISE
        | SPELL_PRIEST_MINDGAMES
        | SPELL_PRIEST_MINDGAMES_VENTHYR => Some(SPELL_PRIEST_SEARING_LIGHT),
        SPELL_PRIEST_HOLY_NOVA => Some(SPELL_PRIEST_LIGHT_ERUPTION),
        _ => None,
    }
}

/// C++ `DivineImageHelpers::Trigger` (`spell_priest.cpp:646-661`).
fn trigger_divine_image_mirror(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster_guid: ObjectGuid,
    divine_image_guid: Option<ObjectGuid>,
) {
    let Some(mirror_spell) = divine_image_spell_to_cast(ctx.proc_spell_id) else {
        return;
    };
    let target_guid = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty() && Some(t.guid) != divine_image_guid)
        .map_or(ctx.owner.guid, |t| t.guid);
    ctx.push_action(cast_action(
        caster_guid,
        target_guid,
        mirror_spell,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        Some(ctx.spell_id),
    ));
}

/// `392988` - Divine Image (`spell_priest.cpp:664-716`).
fn handle_divine_image(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let trigger_flags = TRIGGERED_IGNORE_CAST_IN_PROGRESS
        | TRIGGERED_DISALLOW_PROC_EVENTS
        | TRIGGERED_DONT_REPORT_CAST_ERROR;
    if let Some(image_guid) = find_divine_image_summon(ctx) {
        let should_teleport = ctx.target.as_ref().is_some_and(|snap| {
            snap.guid == image_guid
                && ctx.owner.distance_3d(snap.x, snap.y, snap.z) > DIVINE_IMAGE_TELEPORT_RANGE
        });
        if should_teleport {
            ctx.push_action(ScriptActionLikeCpp::Teleport {
                target: image_guid,
                map_id: ctx.owner.map_id,
                x: ctx.owner.x,
                y: ctx.owner.y,
                z: ctx.owner.z,
                o: ctx.owner.o,
            });
        }
        ctx.push_action(cast_action(
            image_guid,
            image_guid,
            SPELL_PRIEST_DIVINE_IMAGE_EMPOWER,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
            None,
        ));
    } else {
        ctx.push_action(cast_action(
            owner_guid,
            owner_guid,
            SPELL_PRIEST_DIVINE_IMAGE_SUMMON,
            trigger_flags,
            None,
            Some(ctx.spell_id),
        ));
        trigger_divine_image_mirror(ctx, owner_guid, None);
    }
    ctx.push_action(cast_action(
        owner_guid,
        owner_guid,
        SPELL_PRIEST_DIVINE_IMAGE_EMPOWER_STACK,
        trigger_flags,
        None,
        Some(ctx.spell_id),
    ));
}

/// `405216` - Divine Image (Spell Cast Check) (`spell_priest.cpp:718-773`).
fn handle_divine_image_spell_triggered(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = find_divine_image_summon(ctx).is_some();
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            if let Some(image_guid) = find_divine_image_summon(ctx) {
                trigger_divine_image_mirror(ctx, image_guid, Some(image_guid));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 0 => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: ctx.owner.guid,
                spell_id: SPELL_PRIEST_DIVINE_IMAGE_EMPOWER_STACK,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// `405963` / `409387` - Divine Image independent stack timer (`spell_priest.cpp:775-791`).
///
/// Tracks each stack's independent expiration countdown in
/// `AuraScriptRuntimeStateLikeCpp::ring_i32` (`i32_slots[0]` = active timer count,
/// `i32_slots[1]` = latest scheduled duration ms).
fn handle_divine_image_stack_timer(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let duration_ms = if ctx.max_duration_ms > 0 {
                ctx.max_duration_ms
            } else if ctx.duration_ms > 0 {
                ctx.duration_ms
            } else {
                DIVINE_IMAGE_DEFAULT_DURATION_MS
            };
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.ring_i32.push(duration_ms);
                st.i32_slots[0] = i32::try_from(st.ring_i32.len()).unwrap_or(i32::MAX);
                st.i32_slots[1] = duration_ms;
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let step_ms = i32::try_from(ctx.amplitude_ms).unwrap_or(i32::MAX);
            if step_ms <= 0 {
                return;
            }
            let expired = with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                ctx.spell_id,
                caster_key,
                |st| {
                    let mut expired_count = 0usize;
                    st.ring_i32.retain_mut(|remaining| {
                        *remaining = remaining.saturating_sub(step_ms);
                        if *remaining <= 0 {
                            expired_count += 1;
                            false
                        } else {
                            true
                        }
                    });
                    st.i32_slots[0] = i32::try_from(st.ring_i32.len()).unwrap_or(i32::MAX);
                    expired_count
                },
            );
            for _ in 0..expired {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: ctx.owner.guid,
                    spell_id: ctx.spell_id,
                    caster_filter: None,
                    delta: -1,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// `33110` - Prayer of Mending (Heal) Divine Service bonus (`spell_priest.cpp:793-813`).
fn handle_divine_service(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcHealing || ctx.hit_heal <= 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_PRIEST_DIVINE_SERVICE) {
        return;
    }
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let raw_stacks = target.aura_stacks(SPELL_PRIEST_PRAYER_OF_MENDING_AURA);
    let stacks = if raw_stacks > 0 {
        raw_stacks
    } else if target.has_aura(SPELL_PRIEST_PRAYER_OF_MENDING_AURA) {
        1
    } else {
        0
    };
    if stacks == 0 {
        return;
    }
    let per_stack_pct = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_DIVINE_SERVICE_PCT_PER_STACK
    };
    let bonus_pct = per_stack_pct.saturating_mul(i32::from(stacks));
    ctx.hit_heal = add_pct_i32(ctx.hit_heal, bonus_pct);
}

fn check_shadow_energize_power_type(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    expected_effect_index: u8,
) {
    if ctx.effect_index != expected_effect_index {
        return;
    }
    let required_power_type = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0] as u8
    } else {
        PowerType::Insanity as u8
    };
    if ctx.caster.power_type != required_power_type {
        ctx.prevent_hit_default_effect();
    }
}

/// `122121` - Divine Star (Shadow) (`spell_priest.cpp:815-830`).
fn handle_divine_star_shadow(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook == SpellHookKindLikeCpp::EffectHitTarget {
        check_shadow_energize_power_type(ctx, 2);
    }
}

/// `391339` - Empowered Renew (`spell_priest.cpp:951-978`).
fn handle_empowered_renew(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let estimated_total_heal = if ctx.proc_heal > 0 {
        i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX)
    } else {
        calculate_pct_i32(ctx.owner.spell_power.max(0), RENEW_ESTIMATED_SP_PCT)
    };
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_EMPOWERED_RENEW_PCT
    };
    let heal_amount = calculate_pct_i32(estimated_total_heal, pct);
    ctx.push_action(cast_action(
        ctx.owner.guid,
        target_guid,
        SPELL_PRIEST_EMPOWERED_RENEW_HEAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(heal_amount),
        Some(ctx.spell_id),
    ));
}

/// `414553` - Epiphany (`spell_priest.cpp:980-1007`).
fn handle_epiphany(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            ctx.allow_proc = roll_chance_i32(ctx.amount);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let owner_guid = ctx.owner.guid;
            ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                target: owner_guid,
                spell_id: SPELL_PRIEST_PRAYER_OF_MENDING,
            });
            ctx.push_action(cast_action(
                owner_guid,
                owner_guid,
                SPELL_PRIEST_EPIPHANY_HIGHLIGHT,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `415673` / `415676` - Essence Devourer (Heal) (`spell_priest.cpp:1009-1022`).
fn handle_essence_devourer_heal(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    if ctx.target_list.len() > 1 {
        let pick = rand::thread_rng().gen_range(0..ctx.target_list.len());
        let chosen = ctx.target_list[pick];
        ctx.target_list.clear();
        ctx.target_list.push(chosen);
    }
}

/// `246287` - Evangelism (`spell_priest.cpp:1024-1058`).
fn handle_evangelism(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let atonement_spell_id = if ctx.caster.has_aura(SPELL_PRIEST_TRINITY) {
        SPELL_PRIEST_TRINITY_EFFECT
    } else {
        SPELL_PRIEST_ATONEMENT_EFFECT
    };
    let Some((target_guid, has_atonement)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| (target.guid, target.has_aura(atonement_spell_id)))
    else {
        return;
    };
    if !has_atonement {
        return;
    }
    let extra_secs = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        EVANGELISM_DEFAULT_EXTEND_SECS
    };
    let base_duration_ms = if ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else {
        ATONEMENT_BASE_DURATION_MS
    };
    let next_duration_ms = base_duration_ms.saturating_add(extra_secs.saturating_mul(1_000));
    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
        target: target_guid,
        spell_id: atonement_spell_id,
        caster_filter: Some(ctx.caster.guid),
        duration_ms: next_duration_ms,
        refresh_max: true,
    });
}

/// `33110` - Prayer of Mending (Heal) Focused Mending bonus (`spell_priest.cpp:1060-1083`).
fn handle_focused_mending(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcHealing || ctx.hit_heal <= 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_PRIEST_FOCUSED_MENDING) {
        return;
    }
    let empowered_via_state = (ctx.state.flag_bits & FOCUSED_MENDING_EMPOWERED_BIT) != 0;
    let empowered_via_aura = ctx.target.as_ref().is_some_and(|target| {
        get_aura_script_state_like_cpp(
            target.guid,
            SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
            ctx.caster.guid,
        )
        .is_some_and(|st| (st.flag_bits & FOCUSED_MENDING_EMPOWERED_BIT) != 0)
    });
    if !empowered_via_state && !empowered_via_aura {
        return;
    }
    let bonus_pct = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_FOCUSED_MENDING_PCT
    };
    ctx.hit_heal = add_pct_i32(ctx.hit_heal, bonus_pct);
}

/// `47788` - Guardian Spirit (`spell_priest.cpp:1085-1127`).
fn handle_guardian_spirit(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            let heal_pct = if (1..=100).contains(&ctx.amount) {
                ctx.amount
            } else {
                DEFAULT_GUARDIAN_SPIRIT_HEAL_PCT
            };
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[0] = heal_pct;
            });
            // Unlimited absorb until lethal hit triggers the save.
            ctx.amount = -1;
        }
        AuraHookKindLikeCpp::OnEffectAbsorb => {
            if ctx.absorb_damage == 0 || u64::from(ctx.absorb_damage) < ctx.owner.health {
                return;
            }
            let stored_pct =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .map_or(0, |st| st.i32_slots[0]);
            let heal_pct = if (1..=100).contains(&stored_pct) {
                stored_pct
            } else if (1..=100).contains(&ctx.amount) {
                ctx.amount
            } else {
                DEFAULT_GUARDIAN_SPIRIT_HEAL_PCT
            };
            let heal_amount = count_pct_from_max_health_i32(ctx.owner.max_health, heal_pct);
            let owner_guid = ctx.owner.guid;
            let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
            // Remove Guardian Spirit BEFORE casting heal so the 40% healing bonus does not amplify the save.
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: ctx.spell_id,
                caster_filter,
                remove_mode: AURA_REMOVE_BY_ENEMY_SPELL,
            });
            ctx.push_action(cast_action(
                owner_guid,
                owner_guid,
                SPELL_PRIEST_GUARDIAN_SPIRIT_HEAL,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(heal_amount),
                None,
            ));
            ctx.absorbed_amount = ctx.absorb_damage;
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// `120644` - Halo (Shadow) (`spell_priest.cpp:1129-1144`).
fn handle_halo_shadow(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook == SpellHookKindLikeCpp::EffectHitTarget {
        check_shadow_energize_power_type(ctx, 1);
    }
}
