// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard B3:
//! `operation_gnomeregan.cpp` [1], `winter_veil.cpp` [3], and
//! `zalazane_fall.cpp` [2]).

use rand::Rng;
use wow_data::spell::aura_types;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::events_b1::{aura_remove_self, spell_cast_unit};

// C++ `enum BasicOrdersEmote` (`operation_gnomeregan.cpp:22-29`) and `Emote` (`SharedDefines.h`).
const SPELL_TEST_SALUTE: u32 = 73_835;
const SPELL_TEST_ROAR: u32 = 73_836;
const SPELL_TEST_CHEER: u32 = 73_725;
const SPELL_TEST_DANCE: u32 = 73_837;
const SPELL_TEST_STOP_DANCE: u32 = 73_886;
const EMOTE_ONESHOT_CHEER: u32 = 4;
const EMOTE_STATE_DANCE: u32 = 10;
const EMOTE_ONESHOT_ROAR: u32 = 15;
const EMOTE_STATE_NONE: u32 = 30;
const EMOTE_ONESHOT_SALUTE: u32 = 66;
const BASIC_ORDERS_EMOTE_APPLIED_BIT: u32 = 1 << 0;

// C++ `enum Mistletoe` (`winter_veil.cpp:25-30`).
const MISTLETOE_SPELLS: [u32; 3] = [
    26_207, // SPELL_CREATE_HOLLY
    26_206, // SPELL_CREATE_MISTLETOE
    45_036, // SPELL_CREATE_SNOWFLAKES
];

// C++ `WonderboltTransformSpells` (`winter_veil.cpp:60-74`).
const WONDERBOLT_TRANSFORM_SPELLS: [u32; 4] = [
    26_157, // SPELL_PX_238_WINTER_WONDERVOLT_TRANSFORM_1
    26_272, // SPELL_PX_238_WINTER_WONDERVOLT_TRANSFORM_2
    26_273, // SPELL_PX_238_WINTER_WONDERVOLT_TRANSFORM_3
    26_274, // SPELL_PX_238_WINTER_WONDERVOLT_TRANSFORM_4
];

// C++ `enum ReindeerTransformation` (`winter_veil.cpp:104-111`).
const SPELL_FLYING_REINDEER_310: u32 = 44_827;
const SPELL_FLYING_REINDEER_280: u32 = 44_825;
const SPELL_FLYING_REINDEER_60: u32 = 44_824;
const SPELL_REINDEER_100: u32 = 25_859;
const SPELL_REINDEER_60: u32 = 25_858;
const REINDEER_CASTER_MOUNTED_BIT: u32 = 1 << 0;

// C++ `zalazane_fall.cpp` (`npc_troll_volunteer` mount models & `spell_voljin_war_drums`).
const TROLL_VOLUNTEER_MOUNT_MODELS: [i32; 4] = [6_471, 6_473, 6_469, 6_472];
const MOUNT_CHECK_OWNER_MOUNTED_BIT: u32 = 1 << 0;
const MOUNT_CHECK_TARGET_MOUNTED_BIT: u32 = 1 << 1;
const MOUNT_CHECK_ACTION_MOUNT_BIT: u32 = 1 << 2;
const MOUNT_CHECK_ACTION_DISMOUNT_BIT: u32 = 1 << 3;
const MOUNT_CHECK_SPEED_SYNCED_BIT: u32 = 1 << 4;

const SPELL_MOTIVATE_1: u32 = 75_088;
const SPELL_MOTIVATE_2: u32 = 75_086;
const NPC_CITIZEN_1: u32 = 40_256;
const NPC_CITIZEN_2: u32 = 40_257;

const SPELL_SCRIPTS_B3: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_winter_veil_mistletoe",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_winter_veil_mistletoe,
    ),
    (
        "spell_winter_veil_px_238_winter_wondervolt",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_winter_veil_px_238_winter_wondervolt,
    ),
    (
        "spell_winter_veil_reindeer_transformation",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_winter_veil_reindeer_transformation,
    ),
    (
        "spell_voljin_war_drums",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_voljin_war_drums,
    ),
];

const AURA_SCRIPTS_B3: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_operation_gnomeregan_basic_orders_emote",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_operation_gnomeregan_basic_orders_emote,
    ),
    (
        "spell_mount_check",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_mount_check,
    ),
];

/// Register all `6` Event Shard B3 `ScriptName` bindings into `reg`.
pub(super) fn register_b3(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B3 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B3 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
}

/// `73725` / `73835` / `73836` / `73837` / `73886` —
/// `spell_operation_gnomeregan_basic_orders_emote` (`operation_gnomeregan.cpp:36-69`).
fn handle_operation_gnomeregan_basic_orders_emote(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let (emote_id, is_emote_state) = match ctx.spell_id {
        SPELL_TEST_SALUTE => (EMOTE_ONESHOT_SALUTE, false),
        SPELL_TEST_ROAR => (EMOTE_ONESHOT_ROAR, false),
        SPELL_TEST_CHEER => (EMOTE_ONESHOT_CHEER, false),
        SPELL_TEST_DANCE => (EMOTE_STATE_DANCE, true),
        SPELL_TEST_STOP_DANCE => (EMOTE_STATE_NONE, true),
        _ => return,
    };
    let owner = ctx.owner.guid;
    ctx.with_runtime_state_mut(|st| {
        st.i32_slots[0] = i32::try_from(emote_id).unwrap_or(0);
        st.i32_slots[1] = i32::from(is_emote_state);
        st.flag_bits |= BASIC_ORDERS_EMOTE_APPLIED_BIT;
    });
    ctx.push_action(ScriptActionLikeCpp::ScheduleDelayedEvent {
        owner_guid: owner,
        delay_ms: 0,
        event: DelayedScriptEventLikeCpp::PartyTimeEmote {
            target_guid: owner,
            emote_id,
            remaining_ticks: 1,
            interval_ms: 0,
        },
    });
    aura_remove_self(ctx);
}

/// `26218` — `spell_winter_veil_mistletoe` (`winter_veil.cpp:33-58`).
fn handle_winter_veil_mistletoe(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let idx = rand::thread_rng().gen_range(0..MISTLETOE_SPELLS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, MISTLETOE_SPELLS[idx]);
}

/// `26275` — `spell_winter_veil_px_238_winter_wondervolt` (`winter_veil.cpp:77-102`).
fn handle_winter_veil_px_238_winter_wondervolt(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some((target_guid, already_transformed)) =
        ctx.target.as_ref().filter(|t| !t.guid.is_empty()).map(|t| {
            let has_any = WONDERBOLT_TRANSFORM_SPELLS.iter().any(|&s| t.has_aura(s));
            (t.guid, has_any)
        })
    else {
        return;
    };
    if already_transformed {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..WONDERBOLT_TRANSFORM_SPELLS.len());
    ctx.cast_triggered(target_guid, target_guid, WONDERBOLT_TRANSFORM_SPELLS[idx]);
}

/// `25860` — `spell_winter_veil_reindeer_transformation` (`winter_veil.cpp:114-161`).
fn handle_winter_veil_reindeer_transformation(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let mounted = (ctx.state.flag_bits & REINDEER_CASTER_MOUNTED_BIT) != 0
        || ctx.caster.has_aura(aura_types::SPELL_AURA_MOUNTED as u32)
        || [
            SPELL_FLYING_REINDEER_310,
            SPELL_FLYING_REINDEER_280,
            SPELL_FLYING_REINDEER_60,
            SPELL_REINDEER_100,
            SPELL_REINDEER_60,
        ]
        .iter()
        .any(|&s| ctx.caster.has_aura(s));
    if !mounted {
        return;
    }

    let fly_speed = ctx.state.f32_slots[0];
    let run_speed = ctx.state.f32_slots[1];
    let reindeer_spell = if fly_speed >= 4.1_f32 {
        SPELL_FLYING_REINDEER_310
    } else if fly_speed >= 3.8_f32 {
        SPELL_FLYING_REINDEER_280
    } else if fly_speed >= 1.6_f32 {
        SPELL_FLYING_REINDEER_60
    } else if run_speed >= 2.0_f32 {
        SPELL_REINDEER_100
    } else {
        SPELL_REINDEER_60
    };

    let caster = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
        target: caster,
        aura_type: aura_types::SPELL_AURA_MOUNTED as u16,
    });
    ctx.cast_triggered(caster, caster, reindeer_spell);
}

/// `75420` — `spell_mount_check` (`zalazane_fall.cpp:337-368`).
fn handle_mount_check(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let Some((owner_guid, owner_snap_mounted)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(aura_types::SPELL_AURA_MOUNTED as u32)))
    else {
        return;
    };

    let target_guid = ctx.owner.guid;
    let target_snap_mounted = ctx.owner.has_aura(aura_types::SPELL_AURA_MOUNTED as u32);
    let default_mount_idx = usize::try_from(target_guid.counter().unsigned_abs() % 4).unwrap_or(0);
    let fallback_mount_model = TROLL_VOLUNTEER_MOUNT_MODELS[default_mount_idx];

    let should_remove_mounted_aura = ctx.with_runtime_state_mut(|st| {
        let owner_mounted =
            owner_snap_mounted || (st.flag_bits & MOUNT_CHECK_OWNER_MOUNTED_BIT) != 0;
        let target_mounted =
            target_snap_mounted || (st.flag_bits & MOUNT_CHECK_TARGET_MOUNTED_BIT) != 0;
        st.guid_slots[0] = Some(owner_guid);
        st.flag_bits &= !(MOUNT_CHECK_ACTION_MOUNT_BIT | MOUNT_CHECK_ACTION_DISMOUNT_BIT);

        let mut remove_mounted_aura = false;
        if owner_mounted && !target_mounted {
            let mount_model = if st.i32_slots[0] > 0 {
                st.i32_slots[0]
            } else {
                fallback_mount_model
            };
            st.i32_slots[1] = mount_model;
            st.flag_bits |= MOUNT_CHECK_TARGET_MOUNTED_BIT | MOUNT_CHECK_ACTION_MOUNT_BIT;
        } else if !owner_mounted && target_mounted {
            st.i32_slots[1] = 0;
            st.flag_bits &= !MOUNT_CHECK_TARGET_MOUNTED_BIT;
            st.flag_bits |= MOUNT_CHECK_ACTION_DISMOUNT_BIT;
            remove_mounted_aura = target_snap_mounted;
        }

        let owner_run_rate = if st.f32_slots[0] > 0.0_f32 {
            st.f32_slots[0]
        } else if owner_mounted {
            2.0_f32
        } else {
            1.0_f32
        };
        let owner_walk_rate = if st.f32_slots[1] > 0.0_f32 {
            st.f32_slots[1]
        } else {
            1.0_f32
        };
        st.f32_slots[2] = owner_run_rate;
        st.f32_slots[3] = owner_walk_rate;
        st.flag_bits |= MOUNT_CHECK_SPEED_SYNCED_BIT;
        remove_mounted_aura
    });

    if should_remove_mounted_aura {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: target_guid,
            aura_type: aura_types::SPELL_AURA_MOUNTED as u16,
        });
    }
}

/// `75102` — `spell_voljin_war_drums` (`zalazane_fall.cpp:371-397`).
fn handle_voljin_war_drums(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some((target_guid, target_entry)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.entry))
    else {
        return;
    };
    let motivate_spell = match target_entry {
        NPC_CITIZEN_1 => SPELL_MOTIVATE_1,
        NPC_CITIZEN_2 => SPELL_MOTIVATE_2,
        _ => return,
    };
    let caster = ctx.caster.guid;
    spell_cast_unit(ctx, caster, target_guid, motivate_spell, 0);
}
