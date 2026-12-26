// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard B1:
//! `midsummer.cpp` [11], together with `SCRIPT_NAMES_B`, `register_b`,
//! and shared Shard B helpers).

use std::f32::consts::TAU;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellCastScriptStateLikeCpp, SpellScriptCtxLikeCpp,
    UnitScriptSnapshotLikeCpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All `39` exact `ScriptName` registrations from Shard B of C++
/// `src/server/scripts/Events/` (`midsummer.cpp`, `operation_gnomeregan.cpp`,
/// `pilgrims_bounty.cpp`, `winter_veil.cpp`, `zalazane_fall.cpp`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_B: &[&str] = &[
    // midsummer.cpp (11)
    "spell_midsummer_braziers_hit",
    "spell_midsummer_torch_target_picker",
    "spell_midsummer_torch_toss_land",
    "spell_midsummer_test_ribbon_pole_channel",
    "spell_midsummer_ribbon_pole_periodic_visual",
    "spell_midsummer_juggle_torch",
    "spell_midsummer_torch_catch",
    "spell_midsummer_fling_torch",
    "spell_midsummer_fling_torch_triggered",
    "spell_midsummer_fling_torch_catch",
    "spell_midsummer_fling_torch_missed",
    // operation_gnomeregan.cpp (1)
    "spell_operation_gnomeregan_basic_orders_emote",
    // pilgrims_bounty.cpp (22)
    "spell_gen_slow_roasted_turkey",
    "spell_gen_cranberry_chutney",
    "spell_gen_spice_bread_stuffing",
    "spell_gen_pumpkin_pie",
    "spell_gen_candied_sweet_potato",
    "spell_pilgrims_bounty_feast_on",
    "spell_pilgrims_bounty_well_fed_turkey",
    "spell_pilgrims_bounty_well_fed_cranberry",
    "spell_pilgrims_bounty_well_fed_stuffing",
    "spell_pilgrims_bounty_well_fed_sweet_potatoes",
    "spell_pilgrims_bounty_well_fed_pie",
    "spell_pilgrims_bounty_turkey_tracker",
    "spell_pilgrims_bounty_on_plate_turkey",
    "spell_pilgrims_bounty_on_plate_cranberries",
    "spell_pilgrims_bounty_on_plate_stuffing",
    "spell_pilgrims_bounty_on_plate_sweet_potatoes",
    "spell_pilgrims_bounty_on_plate_pie",
    "spell_pilgrims_bounty_a_serving_of_cranberries",
    "spell_pilgrims_bounty_a_serving_of_turkey",
    "spell_pilgrims_bounty_a_serving_of_stuffing",
    "spell_pilgrims_bounty_a_serving_of_potatoes",
    "spell_pilgrims_bounty_a_serving_of_pie",
    // winter_veil.cpp (3)
    "spell_winter_veil_mistletoe",
    "spell_winter_veil_px_238_winter_wondervolt",
    "spell_winter_veil_reindeer_transformation",
    // zalazane_fall.cpp (2)
    "spell_mount_check",
    "spell_voljin_war_drums",
];

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:64`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

// C++ `enum TorchSpells` (`midsummer.cpp:24-33`).
const SPELL_TORCH_TOSSING_TRAINING: u32 = 45_716;
const SPELL_TORCH_TOSSING_PRACTICE: u32 = 46_630;
const SPELL_TORCH_TOSSING_TRAINING_SUCCESS_ALLIANCE: u32 = 45_719;
const SPELL_TORCH_TOSSING_TRAINING_SUCCESS_HORDE: u32 = 46_651;
const SPELL_TARGET_INDICATOR_COSMETIC: u32 = 46_901;
const SPELL_TARGET_INDICATOR: u32 = 45_723;
const SPELL_BRAZIERS_HIT: u32 = 45_724;

// C++ `enum RibbonPoleData` (`midsummer.cpp:111-120`).
const SPELL_HAS_FULL_MIDSUMMER_SET: u32 = 58_933;
const SPELL_BURNING_HOT_POLE_DANCE: u32 = 58_934;
const SPELL_RIBBON_POLE_PERIODIC_VISUAL: u32 = 45_406;
const SPELL_RIBBON_DANCE: u32 = 29_175;
const SPELL_TEST_RIBBON_POLE_1: u32 = 29_705;
const SPELL_TEST_RIBBON_POLE_2: u32 = 29_726;
const SPELL_TEST_RIBBON_POLE_3: u32 = 29_727;
const RIBBON_DANCE_STEP_MS: i32 = 180_000;
const RIBBON_DANCE_MAX_MS: i32 = 3_600_000;

// C++ `enum JugglingTorch` (`midsummer.cpp:191-208`).
const SPELL_JUGGLE_TORCH_SLOW: u32 = 45_792;
const SPELL_JUGGLE_TORCH_MEDIUM: u32 = 45_806;
const SPELL_JUGGLE_TORCH_FAST: u32 = 45_816;
const SPELL_JUGGLE_TORCH_SELF: u32 = 45_638;
const SPELL_JUGGLE_TORCH_SHADOW_SLOW: u32 = 46_120;
const SPELL_JUGGLE_TORCH_SHADOW_MEDIUM: u32 = 46_118;
const SPELL_JUGGLE_TORCH_SHADOW_FAST: u32 = 46_117;
const SPELL_JUGGLE_TORCH_SHADOW_SELF: u32 = 46_121;
const SPELL_GIVE_TORCH: u32 = 45_280;
const QUEST_TORCH_CATCHING_A: i32 = 11_657;
const QUEST_TORCH_CATCHING_H: i32 = 11_923;
const QUEST_MORE_TORCH_CATCHING_A: i32 = 11_924;
const QUEST_MORE_TORCH_CATCHING_H: i32 = 11_925;

// C++ `enum FlingTorch` (`midsummer.cpp:289-298`).
const SPELL_FLING_TORCH_TRIGGERED: u32 = 45_669;
const SPELL_FLING_TORCH_SHADOW: u32 = 46_105;
const SPELL_JUGGLE_TORCH_MISSED: u32 = 45_676;
const SPELL_TORCHES_CAUGHT: u32 = 45_693;
const SPELL_TORCH_CATCHING_SUCCESS_ALLIANCE: u32 = 46_081;
const SPELL_TORCH_CATCHING_SUCCESS_HORDE: u32 = 46_654;
const SPELL_TORCH_CATCHING_REMOVE_TORCHES: u32 = 46_084;

/// `SpellCastScriptStateLikeCpp::flag_bits` markers for Midsummer quest checks.
const MIDSUMMER_QUEST_TORCH_CATCHING_REWARDED_BIT: u32 = 1 << 0;
const MIDSUMMER_QUEST_TORCH_CATCHING_INCOMPLETE_BIT: u32 = 1 << 1;
const MIDSUMMER_QUEST_MORE_TORCH_CATCHING_INCOMPLETE_BIT: u32 = 1 << 2;

const SPELL_SCRIPTS_B1: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_midsummer_torch_target_picker",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_midsummer_torch_target_picker,
    ),
    (
        "spell_midsummer_torch_toss_land",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_midsummer_torch_toss_land,
    ),
    (
        "spell_midsummer_juggle_torch",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_midsummer_juggle_torch,
    ),
    (
        "spell_midsummer_torch_catch",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_midsummer_torch_catch,
    ),
    (
        "spell_midsummer_fling_torch",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_midsummer_fling_torch,
    ),
    (
        "spell_midsummer_fling_torch_triggered",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_midsummer_fling_torch_triggered,
    ),
    (
        "spell_midsummer_fling_torch_catch",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_midsummer_fling_torch_catch,
    ),
    (
        "spell_midsummer_fling_torch_missed",
        &[SpellHookKindLikeCpp::ObjectAreaTargetSelect],
        handle_midsummer_fling_torch_missed,
    ),
];

const AURA_SCRIPTS_B1: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_midsummer_braziers_hit",
        &[AuraHookKindLikeCpp::AfterEffectApply],
        handle_midsummer_braziers_hit,
    ),
    (
        "spell_midsummer_test_ribbon_pole_channel",
        &[
            AuraHookKindLikeCpp::AfterEffectRemove,
            AuraHookKindLikeCpp::OnEffectPeriodic,
        ],
        handle_midsummer_test_ribbon_pole_channel,
    ),
    (
        "spell_midsummer_ribbon_pole_periodic_visual",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_midsummer_ribbon_pole_periodic_visual,
    ),
];

/// Register all `39` Event Shard B `ScriptName` bindings (`events_b1` +
/// `events_b2` + `events_b3`).
pub(crate) fn register_b(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B1 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B1 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }

    super::events_b2::register_b2(reg);
    super::events_b3::register_b3(reg);
}

/// Effective stack count for `spell_id` on `unit`, falling back to `1` when
/// `active_aura_spell_ids` records presence without an explicit stack entry.
pub(super) fn unit_aura_count(unit: &UnitScriptSnapshotLikeCpp, spell_id: u32) -> u8 {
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

/// Emit a destination-targeted `CastSpell` from a `SpellScript` hook.
fn spell_cast_dest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    dest: Option<(f32, f32, f32)>,
    spell_id: u32,
    triggered_flags: u32,
) {
    let original_caster = ctx.original_caster_guid;
    let cast_item_guid = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target: ObjectGuid::EMPTY,
        spell_id,
        dest,
        triggered_flags,
        bp: [None; 3],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid,
    });
}

/// Emit a triggered `CastSpell` action from an `AuraScript` hook.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    });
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

/// Emit a self-removal `RemoveAura` action mirroring C++ `AuraScript::Remove()`.
pub(super) fn aura_remove_self(ctx: &mut AuraScriptCtxLikeCpp) {
    let target = ctx.owner.guid;
    let spell_id = ctx.spell_id;
    let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Compute a random planar point at `dist` yards from `(x, y, z, o)`, mirroring
/// C++ `GetFirstCollisionPosition(dist, rand_norm() * 2 * M_PI)` on flat ground.
fn random_offset_dest(x: f32, y: f32, z: f32, o: f32, dist: f32) -> (f32, f32, f32) {
    let abs_angle = o + rand::thread_rng().gen_range(0.0_f32..TAU);
    (x + dist * abs_angle.cos(), y + dist * abs_angle.sin(), z)
}

/// `45724` — `spell_midsummer_braziers_hit` (`midsummer.cpp:36-69`).
fn handle_midsummer_braziers_hit(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply
        || ctx.effect_index != 0
        || !ctx.owner.is_player
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let training_done = ctx.owner.has_aura(SPELL_TORCH_TOSSING_TRAINING) && ctx.stack_amount == 8;
    let practice_done = ctx.owner.has_aura(SPELL_TORCH_TOSSING_PRACTICE) && ctx.stack_amount == 20;
    if training_done || practice_done {
        let owner = ctx.owner.guid;
        let success_spell = if ctx.owner.team_is_horde {
            SPELL_TORCH_TOSSING_TRAINING_SUCCESS_HORDE
        } else {
            SPELL_TORCH_TOSSING_TRAINING_SUCCESS_ALLIANCE
        };
        aura_cast_triggered(ctx, owner, owner, success_spell);
        aura_remove_self(ctx);
    }
}

/// `45907` — `spell_midsummer_torch_target_picker` (`midsummer.cpp:72-90`).
fn handle_midsummer_torch_target_picker(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    ctx.cast_triggered(target_guid, target_guid, SPELL_TARGET_INDICATOR_COSMETIC);
    ctx.cast_triggered(target_guid, target_guid, SPELL_TARGET_INDICATOR);
}

/// `46054` — `spell_midsummer_torch_toss_land` (`midsummer.cpp:93-109`).
fn handle_midsummer_torch_toss_land(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(target_guid, caster_guid, SPELL_BRAZIERS_HIT);
}

/// `29705` / `29726` / `29727` — `spell_midsummer_test_ribbon_pole_channel`
/// (`midsummer.cpp:123-163`).
fn handle_midsummer_test_ribbon_pole_channel(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 1 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectRemove => {
            aura_remove_default(ctx, owner, SPELL_RIBBON_POLE_PERIODIC_VISUAL);
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            aura_cast_triggered(ctx, owner, owner, SPELL_RIBBON_POLE_PERIODIC_VISUAL);
            if ctx.owner.has_aura(SPELL_RIBBON_DANCE) {
                let new_max = with_aura_script_state_mut_like_cpp(
                    owner,
                    SPELL_RIBBON_DANCE,
                    ObjectGuid::EMPTY,
                    |st| {
                        let prev = if st.i32_slots[0] > 0 {
                            st.i32_slots[0]
                        } else {
                            RIBBON_DANCE_STEP_MS
                        };
                        let next = prev
                            .saturating_add(RIBBON_DANCE_STEP_MS)
                            .min(RIBBON_DANCE_MAX_MS);
                        st.i32_slots[0] = next;
                        next
                    },
                );
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target: owner,
                    spell_id: SPELL_RIBBON_DANCE,
                    caster_filter: None,
                    duration_ms: new_max,
                    refresh_max: true,
                });
                if new_max == RIBBON_DANCE_MAX_MS
                    && ctx.owner.has_aura(SPELL_HAS_FULL_MIDSUMMER_SET)
                {
                    aura_cast_triggered(ctx, owner, owner, SPELL_BURNING_HOT_POLE_DANCE);
                }
            } else {
                with_aura_script_state_mut_like_cpp(
                    owner,
                    SPELL_RIBBON_DANCE,
                    ObjectGuid::EMPTY,
                    |st| {
                        st.i32_slots[0] = RIBBON_DANCE_STEP_MS;
                    },
                );
                aura_cast_triggered(ctx, owner, owner, SPELL_RIBBON_DANCE);
            }
        }
        _ => {}
    }
}

/// `45406` — `spell_midsummer_ribbon_pole_periodic_visual` (`midsummer.cpp:166-189`).
fn handle_midsummer_ribbon_pole_periodic_visual(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    if !ctx.owner.has_aura(SPELL_TEST_RIBBON_POLE_1)
        && !ctx.owner.has_aura(SPELL_TEST_RIBBON_POLE_2)
        && !ctx.owner.has_aura(SPELL_TEST_RIBBON_POLE_3)
    {
        aura_remove_self(ctx);
    }
}

/// `45819` — `spell_midsummer_juggle_torch` (`midsummer.cpp:211-263`).
fn handle_midsummer_juggle_torch(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(mut spell_dest) = ctx.expl_dest else {
        return;
    };
    let distance = ctx.caster.distance_2d(spell_dest.0, spell_dest.1);
    let (torch_spell_id, torch_shadow_spell_id) = if distance <= 1.5_f32 {
        spell_dest = (ctx.caster.x, ctx.caster.y, ctx.caster.z);
        (SPELL_JUGGLE_TORCH_SELF, SPELL_JUGGLE_TORCH_SHADOW_SELF)
    } else if distance <= 10.0_f32 {
        (SPELL_JUGGLE_TORCH_SLOW, SPELL_JUGGLE_TORCH_SHADOW_SLOW)
    } else if distance <= 20.0_f32 {
        (SPELL_JUGGLE_TORCH_MEDIUM, SPELL_JUGGLE_TORCH_SHADOW_MEDIUM)
    } else {
        (SPELL_JUGGLE_TORCH_FAST, SPELL_JUGGLE_TORCH_SHADOW_FAST)
    };
    let caster = ctx.caster.guid;
    spell_cast_dest(ctx, caster, Some(spell_dest), torch_spell_id, 0);
    spell_cast_dest(ctx, caster, Some(spell_dest), torch_shadow_spell_id, 0);
}

/// `45644` — `spell_midsummer_torch_catch` (`midsummer.cpp:266-287`).
fn handle_midsummer_torch_catch(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(player_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let rewarded = (ctx.state.flag_bits & MIDSUMMER_QUEST_TORCH_CATCHING_REWARDED_BIT) != 0
        || matches!(
            ctx.state.i32_slots[0],
            QUEST_TORCH_CATCHING_A | QUEST_TORCH_CATCHING_H
        );
    if rewarded {
        spell_cast_unit(ctx, player_guid, player_guid, SPELL_GIVE_TORCH, 0);
    }
}

/// `46747` — `spell_midsummer_fling_torch` (`midsummer.cpp:301-319`).
fn handle_midsummer_fling_torch(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster = ctx.caster.guid;
    let dest = random_offset_dest(
        ctx.caster.x,
        ctx.caster.y,
        ctx.caster.z,
        ctx.caster.o,
        30.0_f32,
    );
    spell_cast_dest(
        ctx,
        caster,
        Some(dest),
        SPELL_FLING_TORCH_TRIGGERED,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
    spell_cast_dest(ctx, caster, Some(dest), SPELL_FLING_TORCH_SHADOW, 0);
}

/// `45669` — `spell_midsummer_fling_torch_triggered` (`midsummer.cpp:322-346`).
fn handle_midsummer_fling_torch_triggered(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(hit_pos) = ctx.hit_dest else {
        return;
    };
    if ctx.caster.distance_2d(hit_pos.0, hit_pos.1) > 3.0_f32 {
        ctx.prevent_hit_default_effect();
        let caster = ctx.caster.guid;
        let miss_dest = ctx.expl_dest.or(Some(hit_pos));
        spell_cast_dest(ctx, caster, miss_dest, SPELL_JUGGLE_TORCH_MISSED, 0);
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster,
            spell_id: SPELL_TORCHES_CAUGHT,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// Required catch count (`3` for normal quest, `9` for daily, `0` otherwise).
const fn fling_torch_required_catches(state: &SpellCastScriptStateLikeCpp) -> u8 {
    if (state.flag_bits & MIDSUMMER_QUEST_TORCH_CATCHING_INCOMPLETE_BIT) != 0
        || matches!(
            state.i32_slots[0],
            QUEST_TORCH_CATCHING_A | QUEST_TORCH_CATCHING_H
        )
    {
        3
    } else if (state.flag_bits & MIDSUMMER_QUEST_MORE_TORCH_CATCHING_INCOMPLETE_BIT) != 0
        || matches!(
            state.i32_slots[0],
            QUEST_MORE_TORCH_CATCHING_A | QUEST_MORE_TORCH_CATCHING_H
        )
    {
        9
    } else {
        0
    }
}

/// `45671` — `spell_midsummer_fling_torch_catch` (`midsummer.cpp:349-405`).
fn handle_midsummer_fling_torch_catch(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.expl_dest.is_none()
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some((player_guid, team_is_horde, x, y, z, o, caught_count)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| {
            (
                t.guid,
                t.team_is_horde,
                t.x,
                t.y,
                t.z,
                t.o,
                unit_aura_count(t, SPELL_TORCHES_CAUGHT),
            )
        })
    else {
        return;
    };
    if player_guid != ctx.caster.guid {
        return;
    }
    let required_catches = fling_torch_required_catches(ctx.state);
    if required_catches == 0 {
        return;
    }

    if caught_count >= required_catches {
        let success_spell = if team_is_horde {
            SPELL_TORCH_CATCHING_SUCCESS_HORDE
        } else {
            SPELL_TORCH_CATCHING_SUCCESS_ALLIANCE
        };
        spell_cast_unit(ctx, player_guid, player_guid, success_spell, 0);
        spell_cast_unit(
            ctx,
            player_guid,
            player_guid,
            SPELL_TORCH_CATCHING_REMOVE_TORCHES,
            0,
        );
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: player_guid,
            spell_id: SPELL_TORCHES_CAUGHT,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    } else {
        let dest = random_offset_dest(x, y, z, o, 15.0_f32);
        spell_cast_unit(ctx, player_guid, player_guid, SPELL_TORCHES_CAUGHT, 0);
        spell_cast_dest(
            ctx,
            player_guid,
            Some(dest),
            SPELL_FLING_TORCH_TRIGGERED,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        );
        spell_cast_dest(ctx, player_guid, Some(dest), SPELL_FLING_TORCH_SHADOW, 0);
    }
}

/// `45676` — `spell_midsummer_fling_torch_missed` (`midsummer.cpp:408-424`).
fn handle_midsummer_fling_torch_missed(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || !matches!(ctx.effect_index, 0 | 2) {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.target_list.retain(|&guid| guid == caster_guid);
}
