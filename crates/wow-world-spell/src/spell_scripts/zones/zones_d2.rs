// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard D2:
//! `zone_storm_peaks.cpp` quest spells [7] and `zone_wintergrasp.cpp` [5]).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_d1::{
    AURA_REMOVE_BY_DEFAULT, aura_remove_default, roll_chance_i, spell_cast_unit,
};

// C++ `enum MountingHodirsHelm` (`zone_storm_peaks.cpp:1141-1146`).
const TEXT_PRONOUNCEMENT_1: i32 = 30_906;
const TEXT_PRONOUNCEMENT_2: i32 = 30_907;
const NPC_HODIRS_HELM_KC: u32 = 30_210;
const PRONOUNCEMENT_WHISPERED_BIT: u32 = 1 << 0;

// C++ `enum JormuttarIsSooFat` (`zone_storm_peaks.cpp:1178-1183`).
const SPELL_CREATE_BEAR_FLANK: u32 = 56_566;
const SPELL_BEAR_FLANK_FAIL: u32 = 56_569;
const TEXT_CARVE_FAIL: i32 = 30_986;
const BEAR_FLANK_FAIL_WHISPERED_BIT: u32 = 1 << 0;

// C++ `enum AmpleInspiration` (`zone_storm_peaks.cpp:1228-1237`).
const MAMMOTH_EXPLOSION_SPELLS: [u32; 10] = [
    3_617,  // SPELL_QUIET_SUICIDE
    57_444, // SPELL_SUMMON_MAIN_MAMMOTH_MEAT
    54_627, // SPELL_MAMMOTH_SUMMON_OBJECT_1 (x3)
    54_627, 54_627, 54_628, // SPELL_MAMMOTH_SUMMON_OBJECT_2 (x3)
    54_628, 54_628, 54_623, // SPELL_MAMMOTH_SUMMON_OBJECT_3 (x2)
    54_623,
];
const ITEM_EXPLOSIVE_DEVICE: i32 = 40_686;
const STORM_PEAKS_DESTROY_ITEM_BIT: u32 = 1 << 0;

// C++ `enum MendingFences` (`zone_storm_peaks.cpp:1299-1302`).
const SPELL_SUMMON_EARTHEN: u32 = 55_528;

// C++ `zone_wintergrasp.cpp` constants (`SharedDefines.h:8070`, `zone_wintergrasp.cpp:53-64,417-439`).
const SPELL_RIDE_WG_VEHICLE: u32 = 60_968;
const SPELL_WINTERGRASP_TELEPORT_TRIGGER: u32 = 54_643;
const AREA_WINTERGRASP: u32 = 4_197;
const MAP_NORTHREND: u16 = 571;

/// `SpellCastScriptStateLikeCpp::flag_bits` markers for Wintergrasp Battlefield
/// defender checks in `spell_wintergrasp_defender_teleport`.
const WG_BATTLEFIELD_ACTIVE_BIT: u32 = 1 << 0;
const WG_DEFENDER_IS_HORDE_BIT: u32 = 1 << 1;
const WG_BATTLEFIELD_ABSENT_BIT: u32 = 1 << 2;

const SPELL_SCRIPTS_D2: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    // zone_storm_peaks.cpp quests (5 SpellScripts)
    (
        "spell_storm_peaks_remove_collapsing_cave_aura",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_storm_peaks_remove_collapsing_cave_aura,
    ),
    (
        "spell_storm_peaks_bear_flank_master",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_storm_peaks_bear_flank_master,
    ),
    (
        "spell_storm_peaks_mammoth_explosion_master",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_storm_peaks_mammoth_explosion_master,
    ),
    (
        "spell_storm_peaks_unstable_explosive_detonation",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_storm_peaks_unstable_explosive_detonation,
    ),
    (
        "spell_storm_peaks_call_of_earth",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_storm_peaks_call_of_earth,
    ),
    // zone_wintergrasp.cpp (4 SpellScripts)
    (
        "spell_wintergrasp_force_building",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_wintergrasp_force_building,
    ),
    (
        "spell_wintergrasp_grab_passenger",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_wintergrasp_grab_passenger,
    ),
    (
        "spell_wintergrasp_defender_teleport",
        &[SpellHookKindLikeCpp::CheckCast],
        handle_wintergrasp_defender_teleport,
    ),
    (
        "spell_wintergrasp_defender_teleport_trigger",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_wintergrasp_defender_teleport_trigger,
    ),
];

const AURA_SCRIPTS_D2: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    // zone_storm_peaks.cpp quests (2 AuraScripts)
    (
        "spell_storm_peaks_read_pronouncement",
        &[AuraHookKindLikeCpp::AfterEffectApply],
        handle_storm_peaks_read_pronouncement,
    ),
    (
        "spell_storm_peaks_bear_flank_fail",
        &[AuraHookKindLikeCpp::AfterEffectApply],
        handle_storm_peaks_bear_flank_fail,
    ),
    // zone_wintergrasp.cpp (1 AuraScript)
    (
        "spell_wintergrasp_tenacity_refresh",
        &[
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_wintergrasp_tenacity_refresh,
    ),
];

/// Register all `12` Northrend Zone Shard D2 `ScriptName` bindings into `reg`.
pub(super) fn register_d2(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_D2 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_D2 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
}

/// `55693` — `spell_storm_peaks_remove_collapsing_cave_aura`
/// (`zone_storm_peaks.cpp:1119-1135`).
fn handle_storm_peaks_remove_collapsing_cave_aura(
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
    let Ok(aura_spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if aura_spell_id == 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: aura_spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `56278` — `spell_storm_peaks_read_pronouncement`
/// (`zone_storm_peaks.cpp:1149-1172`).
fn handle_storm_peaks_read_pronouncement(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply
        || ctx.effect_index != 0
        || !ctx.owner.is_player
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner = ctx.owner.guid;
    ctx.with_runtime_state_mut(|st| {
        st.i32_slots[0] = TEXT_PRONOUNCEMENT_1;
        st.i32_slots[1] = TEXT_PRONOUNCEMENT_2;
        st.flag_bits |= PRONOUNCEMENT_WHISPERED_BIT;
    });
    ctx.push_action(ScriptActionLikeCpp::KillCredit {
        player: owner,
        creature_entry: NPC_HODIRS_HELM_KC,
    });
}

/// `56565` — `spell_storm_peaks_bear_flank_master`
/// (`zone_storm_peaks.cpp:1186-1202`).
fn handle_storm_peaks_bear_flank_master(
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
    let spell_id = if roll_chance_i(20) {
        SPELL_CREATE_BEAR_FLANK
    } else {
        SPELL_BEAR_FLANK_FAIL
    };
    spell_cast_unit(ctx, target_guid, target_guid, spell_id, 0);
}

/// `56569` — `spell_storm_peaks_bear_flank_fail`
/// (`zone_storm_peaks.cpp:1205-1222`).
fn handle_storm_peaks_bear_flank_fail(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply
        || ctx.effect_index != 0
        || !ctx.owner.is_player
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    ctx.with_runtime_state_mut(|st| {
        st.i32_slots[0] = TEXT_CARVE_FAIL;
        st.flag_bits |= BEAR_FLANK_FAIL_WHISPERED_BIT;
    });
}

/// `54581` — `spell_storm_peaks_mammoth_explosion_master`
/// (`zone_storm_peaks.cpp:1240-1273`).
fn handle_storm_peaks_mammoth_explosion_master(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster = ctx.caster.guid;
    for spell_id in MAMMOTH_EXPLOSION_SPELLS {
        spell_cast_unit(ctx, caster, caster, spell_id, 0);
    }
}

/// `54892` — `spell_storm_peaks_unstable_explosive_detonation`
/// (`zone_storm_peaks.cpp:1276-1293`).
fn handle_storm_peaks_unstable_explosive_detonation(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 1
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.i32_slots[0] = ITEM_EXPLOSIVE_DEVICE;
    ctx.state.i32_slots[1] = 1;
    ctx.state.flag_bits |= STORM_PEAKS_DESTROY_ITEM_BIT;
}

/// `55512` — `spell_storm_peaks_call_of_earth`
/// (`zone_storm_peaks.cpp:1305-1323`).
fn handle_storm_peaks_call_of_earth(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster = ctx.caster.guid;
    let count = rand::thread_rng().gen_range(2u8..=6u8);
    for _ in 0..count {
        ctx.cast_triggered(caster, caster, SPELL_SUMMON_EARTHEN);
    }
}

/// `49899` / `56659` / `56662` / `56664` / `61409` —
/// `spell_wintergrasp_force_building` (`zone_wintergrasp.cpp:353-376`).
fn handle_wintergrasp_force_building(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Ok(build_spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if build_spell_id == 0 {
        return;
    }
    spell_cast_unit(ctx, target_guid, target_guid, build_spell_id, 0);
}

/// `61178` — `spell_wintergrasp_grab_passenger` (`zone_wintergrasp.cpp:379-391`).
fn handle_wintergrasp_grab_passenger(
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
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    let caster = ctx.caster.guid;
    spell_cast_unit(ctx, target_guid, caster, SPELL_RIDE_WG_VEHICLE, 0);
}

/// `54640` — `spell_wintergrasp_defender_teleport`
/// (`zone_wintergrasp.cpp:423-439`).
fn handle_wintergrasp_defender_teleport(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if (ctx.state.flag_bits & WG_BATTLEFIELD_ABSENT_BIT) != 0 {
        return;
    }
    let Some((zone_id, map_id, team_is_horde, has_trigger_aura)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| {
            (
                t.zone_id,
                t.map_id,
                t.team_is_horde,
                t.has_aura(SPELL_WINTERGRASP_TELEPORT_TRIGGER),
            )
        })
    else {
        return;
    };
    let wg_active = (ctx.state.flag_bits & WG_BATTLEFIELD_ACTIVE_BIT) != 0;
    let wg_present = wg_active || zone_id == AREA_WINTERGRASP || map_id == MAP_NORTHREND;
    if !wg_present {
        return;
    }
    let defender_is_horde = (ctx.state.flag_bits & WG_DEFENDER_IS_HORDE_BIT) != 0;
    let wrong_team_in_wg =
        zone_id == AREA_WINTERGRASP && wg_active && team_is_horde != defender_is_horde;
    if wrong_team_in_wg || has_trigger_aura {
        ctx.reject_cast(SpellCastResult::BadTargets as u8);
    }
}

/// `54643` — `spell_wintergrasp_defender_teleport_trigger`
/// (`zone_wintergrasp.cpp:442-458`).
fn handle_wintergrasp_defender_teleport_trigger(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((map_id, x, y, z, o)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.map_id, t.x, t.y, t.z, t.o))
    else {
        return;
    };
    ctx.expl_dest = Some((x, y, z));
    ctx.state.i32_slots[0] = i32::from(map_id);
    ctx.state.f32_slots[0] = o;
}

/// `58549` / `59911` — `spell_wintergrasp_tenacity_refresh`
/// (`zone_wintergrasp.cpp:462-503`).
fn handle_wintergrasp_tenacity_refresh(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 2 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    let triggered_spell_id = if ctx.proc_spell_id > 0 {
        ctx.proc_spell_id
    } else {
        u32::try_from(ctx.amount).unwrap_or(0)
    };
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.prevent_default_action();
            if triggered_spell_id > 0 {
                let bp = if ctx.damage_bonus != 0 {
                    ctx.damage_bonus
                } else if ctx.proc_spell_id > 0 {
                    ctx.amount
                } else {
                    get_aura_script_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid)
                        .map_or(0, |st| st.i32_slots[0])
                };
                let spell_id = ctx.spell_id;
                ctx.push_action(ScriptActionLikeCpp::CastSpell {
                    caster: owner,
                    target: ObjectGuid::EMPTY,
                    spell_id: triggered_spell_id,
                    dest: None,
                    triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                    bp: [Some(bp), Some(bp), None],
                    original_caster: None,
                    triggering_aura_spell_id: Some(spell_id),
                    cast_item_guid: None,
                });
            }
            let refresh_ms = if ctx.max_duration_ms > 0 {
                ctx.max_duration_ms
            } else {
                ctx.duration_ms
            };
            if refresh_ms > 0 {
                ctx.duration_ms = refresh_ms;
                let caster_filter = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target: owner,
                    spell_id: ctx.spell_id,
                    caster_filter,
                    duration_ms: refresh_ms,
                    refresh_max: false,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            if triggered_spell_id > 0 {
                aura_remove_default(ctx, owner, triggered_spell_id);
            }
        }
        _ => {}
    }
}
