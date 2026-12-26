// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard D1:
//! `zone_storm_peaks.cpp` Jokkum/Rift/Wild Wyrm [12], together with
//! `SCRIPT_NAMES_D`, `register_d`, and shared Shard D helpers).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All `36` exact `ScriptName` registrations from Shard D of C++
/// `src/server/scripts/Northrend/` (`zone_storm_peaks.cpp`,
/// `zone_wintergrasp.cpp`, `zone_zuldrak.cpp`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_D: &[&str] = &[
    // zone_storm_peaks.cpp (19)
    "spell_jokkum_scriptcast",
    "spell_veranus_summon",
    "spell_close_rift",
    "spell_grip",
    "spell_grab_on",
    "spell_thrust_spear",
    "spell_mighty_spear_thrust",
    "spell_low_health_trigger",
    "spell_jaws_of_death_claw_swipe_pct_damage",
    "spell_claw_swipe_check",
    "spell_fatal_strike",
    "spell_player_mount_wyrm",
    "spell_storm_peaks_remove_collapsing_cave_aura",
    "spell_storm_peaks_read_pronouncement",
    "spell_storm_peaks_bear_flank_master",
    "spell_storm_peaks_bear_flank_fail",
    "spell_storm_peaks_mammoth_explosion_master",
    "spell_storm_peaks_unstable_explosive_detonation",
    "spell_storm_peaks_call_of_earth",
    // zone_wintergrasp.cpp (5)
    "spell_wintergrasp_force_building",
    "spell_wintergrasp_grab_passenger",
    "spell_wintergrasp_defender_teleport",
    "spell_wintergrasp_defender_teleport_trigger",
    "spell_wintergrasp_tenacity_refresh",
    // zone_zuldrak.cpp (12)
    "spell_random_ingredient_aura",
    "spell_random_ingredient",
    "spell_pot_check",
    "spell_fetch_ingredient_aura",
    "spell_zuldrak_scourge_disguise",
    "spell_zuldrak_scourge_disguise_instability",
    "spell_zuldrak_scourge_disguise_expiring",
    "spell_zuldrak_drop_disguise",
    "spell_zuldrak_cocooned_not_on_quest",
    "spell_zuldrak_cocooned_on_quest",
    "spell_zuldrak_scourgewagon_explosion",
    "spell_zuldrak_chains_of_the_scourge",
];

// C++ `AuraRemoveMode` (`SpellAuraDefines.h:66,70`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

// C++ `enum JokkumScriptcast` (`zone_storm_peaks.cpp:730-762`).
const SPELL_JOKKUM_SUMMON: u32 = 56_541;
const SPELL_SUMMON_VERANUS_AND_THORIM: u32 = 56_649;

// C++ `enum CloseRift` (`zone_storm_peaks.cpp:884-887`).
const SPELL_DESPAWN_RIFT: u32 = 61_665;

// C++ `enum WildWyrm` (`zone_storm_peaks.cpp:436-489`).
const SPELL_FIGHT_WYRM: u32 = 56_673;
const SPELL_GRIP: u32 = 56_689;
const SPELL_DODGE_CLAWS: u32 = 56_704;
const SPELL_EJECT_PASSENGER_1: u32 = 60_603;
const SPELL_PRY_JAWS_OPEN: u32 = 56_706;
const SPELL_FATAL_STRIKE_DAMAGE: u32 = 60_881;
const ACTION_CLAW_SWIPE_WARN: i32 = 1;
const ACTION_CLAW_SWIPE_DODGE: i32 = 2;
const ACTION_GRIP_FAILING: i32 = 3;
const ACTION_FATAL_STRIKE_MISS: i32 = 5;
const PRY_JAWS_OPEN_PCT_PER_STACK: i32 = 10;

const GRIP_WARNING_BIT: u32 = 1 << 0;
const GRIP_ACTION_FIRED_BIT: u32 = 1 << 1;
const CLAW_SWIPE_WARN_BIT: u32 = 1 << 0;
const CLAW_SWIPE_DODGE_BIT: u32 = 1 << 1;
const FATAL_STRIKE_MISS_BIT: u32 = 1 << 0;

const SPELL_SCRIPTS_D1: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_grab_on",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_grab_on,
    ),
    (
        "spell_low_health_trigger",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_low_health_trigger,
    ),
    (
        "spell_jaws_of_death_claw_swipe_pct_damage",
        &[SpellHookKindLikeCpp::EffectLaunchTarget],
        handle_jaws_of_death_claw_swipe_pct_damage,
    ),
    (
        "spell_fatal_strike",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_fatal_strike,
    ),
];

const AURA_SCRIPTS_D1: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_jokkum_scriptcast",
        &[AuraHookKindLikeCpp::OnEffectApply],
        handle_jokkum_scriptcast,
    ),
    (
        "spell_veranus_summon",
        &[AuraHookKindLikeCpp::OnEffectApply],
        handle_veranus_summon,
    ),
    (
        "spell_close_rift",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_close_rift,
    ),
    (
        "spell_grip",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_grip,
    ),
    (
        "spell_claw_swipe_check",
        &[
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_claw_swipe_check,
    ),
    (
        "spell_player_mount_wyrm",
        &[AuraHookKindLikeCpp::AfterEffectRemove],
        handle_player_mount_wyrm,
    ),
];

/// Register all `36` Northrend Zone Shard D `ScriptName` bindings (`zones_d1`
/// + `zones_d2` + `zones_d3`).
pub(crate) fn register_d(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_D1 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    reg.register_spell_script_with_args(
        "spell_thrust_spear",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_loosen_grip,
        ),
        ScriptArgsLikeCpp::I32(5),
    );
    reg.register_spell_script_with_args(
        "spell_mighty_spear_thrust",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_loosen_grip,
        ),
        ScriptArgsLikeCpp::I32(15),
    );
    for &(name, hooks, f) in AURA_SCRIPTS_D1 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }

    super::zones_d2::register_d2(reg);
    super::zones_d3::register_d3(reg);
}

/// Effective stack count for `spell_id` on `unit`, falling back to `1` when
/// `active_aura_spell_ids` records presence without an explicit stack entry.
fn unit_aura_count(unit: &UnitScriptSnapshotLikeCpp, spell_id: u32) -> u8 {
    let stacks = unit.aura_stacks(spell_id);
    if stacks > 0 {
        stacks
    } else if unit.has_aura(spell_id) {
        1
    } else {
        0
    }
}

/// Emit a unit-targeted `CastSpell` from a `SpellScript` hook with explicit
/// `triggered_flags`.
pub(super) fn spell_cast_unit(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) {
    let original_caster = ctx.original_caster_guid;
    let cast_item_guid = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid,
    });
}

/// Emit a unit-targeted `CastSpell` from an `AuraScript` hook with explicit
/// `triggered_flags`.
pub(super) fn aura_cast_unit(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    });
}

/// Emit a triggered `CastSpell` action from an `AuraScript` hook.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
) {
    aura_cast_unit(ctx, caster, target, spell_id, TRIGGERED_FULL_MASK_LIKE_CPP);
}

/// Emit a `RemoveAura` (`AURA_REMOVE_BY_DEFAULT`) action from an `AuraScript`.
pub(super) fn aura_remove_default(
    ctx: &mut AuraScriptCtxLikeCpp,
    target: ObjectGuid,
    spell_id: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Exact equivalent of C++ `roll_chance_i(int32 chance)`.
pub(super) fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        false
    } else if chance >= 100 {
        true
    } else {
        rand::thread_rng().gen_range(0i32..100i32) < chance
    }
}

/// Exact integer equivalent of C++ `int32(Unit::CountPctFromMaxHealth(pct))`.
fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    let raw = (i128::from(max_health) * i128::from(pct)) / 100;
    i32::try_from(raw.clamp(i128::from(i32::MIN), i128::from(i32::MAX))).unwrap_or(0)
}

/// Pure stack-loss schedule for `spell_grip::DummyTick`
/// (`zone_storm_peaks.cpp:921-932`).
const fn grip_stacks_to_remove(tick_number: u32) -> u32 {
    if tick_number == 0 {
        return 0;
    }
    let period = ((tick_number - 1) % 15) + 1;
    let sequence = (tick_number - 1) / 15;
    if sequence == 0 {
        1
    } else if period > 7 {
        sequence * 2 + 1
    } else {
        sequence * 2
    }
}

/// `61319` — `spell_jokkum_scriptcast` (`zone_storm_peaks.cpp:845-862`).
fn handle_jokkum_scriptcast(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner = ctx.owner.guid;
    aura_cast_triggered(ctx, owner, owner, SPELL_JOKKUM_SUMMON);
}

/// `56650` — `spell_veranus_summon` (`zone_storm_peaks.cpp:865-882`).
fn handle_veranus_summon(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner = ctx.owner.guid;
    aura_cast_triggered(ctx, owner, owner, SPELL_SUMMON_VERANUS_AND_THORIM);
}

/// `56763` — `spell_close_rift` (`zone_storm_peaks.cpp:890-910`).
fn handle_close_rift(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let count = ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = st.i32_slots[0].saturating_add(1);
                st.i32_slots[0]
            });
            if count == 5 {
                aura_cast_triggered(ctx, owner, ObjectGuid::EMPTY, SPELL_DESPAWN_RIFT);
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `56689` — `spell_grip` (`zone_storm_peaks.cpp:913-966`).
fn handle_grip(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let tick_number = ctx.with_runtime_state_mut(|st| {
                let next = u32::try_from(st.i32_slots[0])
                    .unwrap_or(0)
                    .saturating_add(1);
                st.i32_slots[0] = i32::try_from(next).unwrap_or(i32::MAX);
                st.i32_slots[1] = 0;
                st.flag_bits &= !GRIP_ACTION_FIRED_BIT;
                next
            });
            let stacks_to_remove = grip_stacks_to_remove(tick_number);
            let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
            for _ in 0..stacks_to_remove {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter,
                    delta: -1,
                });
            }
            let remaining = ctx
                .stack_amount
                .saturating_sub(u8::try_from(stacks_to_remove).unwrap_or(u8::MAX));
            ctx.stack_amount = remaining;
            ctx.with_runtime_state_mut(|st| {
                let warning = (st.flag_bits & GRIP_WARNING_BIT) != 0;
                if remaining < 15 && !warning {
                    st.flag_bits |= GRIP_WARNING_BIT | GRIP_ACTION_FIRED_BIT;
                    st.i32_slots[1] = ACTION_GRIP_FAILING;
                } else if remaining > 30 {
                    st.flag_bits &= !GRIP_WARNING_BIT;
                }
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            if ctx.remove_mode == AURA_REMOVE_BY_EXPIRE {
                aura_cast_triggered(ctx, owner, ObjectGuid::EMPTY, SPELL_EJECT_PASSENGER_1);
            }
        }
        _ => {}
    }
}

/// `60533` — `spell_grab_on` (`zone_storm_peaks.cpp:969-981`).
fn handle_grab_on(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
        || ctx.effect_value == 0
        || !ctx.caster.has_aura(SPELL_GRIP)
    {
        return;
    }
    let caster = ctx.caster.guid;
    let delta = ctx.effect_value;
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: caster,
        spell_id: SPELL_GRIP,
        caster_filter: Some(caster),
        delta,
    });
}

/// `56690` (`spell_thrust_spear`, `<5>`) and `60586`
/// (`spell_mighty_spear_thrust`, `<15>`) — `spell_loosen_grip`
/// (`zone_storm_peaks.cpp:983-998`).
fn handle_loosen_grip(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
        || !ctx.caster.has_aura(SPELL_GRIP)
    {
        return;
    }
    let Some(stacks_to_lose) = ctx.args.as_i32().filter(|&v| v > 0) else {
        return;
    };
    let caster = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: caster,
        spell_id: SPELL_GRIP,
        caster_filter: None,
        delta: -stacks_to_lose,
    });
}

/// `60596` — `spell_low_health_trigger` (`zone_storm_peaks.cpp:1001-1017`).
fn handle_low_health_trigger(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    ctx.cast_triggered(target_guid, ObjectGuid::EMPTY, spell_id);
}

/// `60776` / `60864` — `spell_jaws_of_death_claw_swipe_pct_damage`
/// (`zone_storm_peaks.cpp:1021-1032`).
fn handle_jaws_of_death_claw_swipe_pct_damage(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectLaunchTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(max_health) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| t.max_health)
    else {
        return;
    };
    ctx.effect_value = count_pct_from_max_health_i32(max_health, ctx.effect_value);
}

/// `56705` — `spell_claw_swipe_check` (`zone_storm_peaks.cpp:1035-1064`).
fn handle_claw_swipe_check(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = ACTION_CLAW_SWIPE_WARN;
                st.flag_bits = CLAW_SWIPE_WARN_BIT;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let dodged = ctx
                .target
                .as_ref()
                .is_some_and(|p| !p.guid.is_empty() && p.has_aura(SPELL_DODGE_CLAWS));
            if dodged {
                ctx.with_runtime_state_mut(|st| {
                    st.i32_slots[0] = ACTION_CLAW_SWIPE_DODGE;
                    st.flag_bits |= CLAW_SWIPE_DODGE_BIT;
                });
                return;
            }
            cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            if let Ok(swipe_spell_id) = u32::try_from(ctx.amount)
                && swipe_spell_id > 0
            {
                aura_cast_unit(ctx, owner, ObjectGuid::EMPTY, swipe_spell_id, 0);
            }
        }
        _ => {}
    }
}

/// `60587` — `spell_fatal_strike` (`zone_storm_peaks.cpp:1067-1093`).
fn handle_fatal_strike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let chance = if ctx.caster.has_aura(SPELL_PRY_JAWS_OPEN) {
        if ctx.state.i32_slots[0] > 0 {
            ctx.state.i32_slots[0]
        } else {
            i32::from(unit_aura_count(&ctx.caster, SPELL_PRY_JAWS_OPEN))
                .saturating_mul(PRY_JAWS_OPEN_PCT_PER_STACK)
        }
    } else {
        0
    };
    if !roll_chance_i(chance) {
        ctx.state.i32_slots[1] = ACTION_FATAL_STRIKE_MISS;
        ctx.state.flag_bits |= FATAL_STRIKE_MISS_BIT;
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, ObjectGuid::EMPTY, SPELL_FATAL_STRIKE_DAMAGE);
}

/// `56672` — `spell_player_mount_wyrm` (`zone_storm_peaks.cpp:1096-1112`).
fn handle_player_mount_wyrm(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner = ctx.owner.guid;
    aura_cast_triggered(ctx, owner, ObjectGuid::EMPTY, SPELL_FIGHT_WYRM);
}
