// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event `SpellScript` + `AuraScript` implementations (Shard A1 of A1..A3):
//! the `10` ram, relay-race, barker, and mount-transformation scripts from
//! `Events/brewfest.cpp` plus `SCRIPT_NAMES_A` (`35` exact names),
//! `register_a`, and shared Shard-A helpers.

use rand::Rng;
use wow_constants::ChatMsg;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `AuraRemoveMode` (`SpellAuraDefines.h:66-70`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

// C++ `enum RamBlaBla` (`brewfest.cpp:25-43`).
const SPELL_GIDDYUP: u32 = 42_924;
const SPELL_RENTAL_RACING_RAM: u32 = 43_883;
const SPELL_SWIFT_WORK_RAM: u32 = 43_880;
const SPELL_RAM_LEVEL_NEUTRAL: u32 = 43_310;
const SPELL_RAM_TROT: u32 = 42_992;
const SPELL_RAM_CANTER: u32 = 42_993;
const SPELL_RAM_GALLOP: u32 = 42_994;
const SPELL_RAM_FATIGUE: u32 = 43_052;
const SPELL_EXHAUSTED_RAM: u32 = 43_332;
const SPELL_RELAY_RACE_TURN_IN: u32 = 44_501;
const SPELL_BREWFEST_QUEST_SPEED_BUNNY_GREEN: u32 = 43_345;
const SPELL_BREWFEST_QUEST_SPEED_BUNNY_YELLOW: u32 = 43_346;
const SPELL_BREWFEST_QUEST_SPEED_BUNNY_RED: u32 = 43_347;

const RAM_FATIGUE_EXHAUSTION_STACKS: u8 = 101;
const RELAY_RACE_DURATION_BONUS_MS: i32 = 30_000;

// C++ `enum RamBlub` (`brewfest.cpp:259-292`).
const QUEST_BARK_FOR_DROHNS_DISTILLERY: i32 = 11_407;
const QUEST_BARK_FOR_TCHALIS_VOODOO_BREWERY: i32 = 11_408;
const QUEST_BARK_BARLEYBREW: i32 = 11_293;
const QUEST_BARK_FOR_THUNDERBREWS: i32 = 11_294;

const SAY_DROHN_DISTILLERY: [i32; 4] = [23_520, 23_521, 23_522, 23_523];
const SAY_TCHALIS_VOODOO: [i32; 4] = [23_524, 23_525, 23_526, 23_527];
const SAY_BARLEYBREW: [i32; 4] = [23_464, 23_465, 23_466, 22_941];
const SAY_THUNDERBREWS: [i32; 4] = [23_467, 23_468, 23_469, 22_942];

const BARKER_QUEST_DROHN_BIT: u32 = 1 << 0;
const BARKER_QUEST_TCHALI_BIT: u32 = 1 << 1;
const BARKER_QUEST_BARLEYBREW_BIT: u32 = 1 << 2;
const BARKER_QUEST_THUNDERBREWS_BIT: u32 = 1 << 3;
const BARKER_TALK_EMITTED_BIT: u32 = 1 << 4;

// C++ `enum BrewfestMountTransformation` (`brewfest.cpp:337-345`).
const SPELL_MOUNT_RAM_100: u32 = 43_900;
const SPELL_MOUNT_RAM_60: u32 = 43_899;
const SPELL_MOUNT_KODO_100: u32 = 49_379;
const SPELL_MOUNT_KODO_60: u32 = 49_378;
const SPELL_BREWFEST_MOUNT_TRANSFORM: u32 = 49_357;
const SPELL_BREWFEST_MOUNT_TRANSFORM_REVERSE: u32 = 52_845;
const MOUNT_TRANSFORM_IS_MOUNTED_BIT: u32 = 1 << 0;
const MOUNT_TRANSFORM_EPIC_SPEED_BIT: u32 = 1 << 1;

/// All `35` exact `ScriptName` registrations from Shard A of `Events/*.cpp`
/// (`brewfest.cpp`, `hallows_end.cpp`, `love_is_in_the_air.cpp`,
/// `lunar_festival.cpp`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_A: &[&str] = &[
    // `brewfest.cpp` (18)
    "spell_brewfest_giddyup",
    "spell_brewfest_ram",
    "spell_brewfest_ram_fatigue",
    "spell_brewfest_apple_trap",
    "spell_brewfest_exhausted_ram",
    "spell_brewfest_relay_race_intro_force_player_to_throw",
    "spell_brewfest_relay_race_turn_in",
    "spell_brewfest_dismount_ram",
    "spell_brewfest_barker_bunny",
    "spell_brewfest_mount_transformation",
    "spell_brewfest_botm_the_beast_within",
    "spell_brewfest_botm_gassy",
    "spell_brewfest_botm_bloated",
    "spell_brewfest_botm_internal_combustion",
    "spell_brewfest_botm_jungle_madness",
    "spell_brewfest_botm_teach_language",
    "spell_brewfest_botm_weak_alcohol",
    "spell_brewfest_botm_empty_bottle_throw_resolve",
    // `hallows_end.cpp` (7)
    "spell_hallow_end_candy",
    "spell_hallow_end_candy_pirate",
    "spell_hallow_end_trick",
    "spell_hallow_end_trick_or_treat",
    "spell_hallow_end_tricky_treat",
    "spell_hallow_end_wand",
    "spell_hallows_end_powder_blast",
    // `love_is_in_the_air.cpp` (9)
    "spell_love_is_in_the_air_romantic_picnic",
    "spell_love_is_in_the_air_create_heart_candy",
    "spell_love_is_in_the_air_fragrant_air_analysis",
    "spell_love_is_in_the_air_heavily_perfumed",
    "spell_love_is_in_the_air_recently_analyzed",
    "spell_love_is_in_the_air_sample_satisfaction",
    "spell_love_is_in_the_air_service_uniform",
    "spell_love_is_in_the_air_cancel_service_uniform",
    "spell_love_is_in_the_air_perfume_cologne_immune",
    // `lunar_festival.cpp` (1)
    "spell_lunar_festival_elune_candle",
];

/// Register all `35` Shard-A Event `ScriptName` bindings (`events_a1`..=`events_a3`)
/// into `reg`.
pub(crate) fn register_a(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a1(reg);
    super::events_a2::register_a2(reg);
    super::events_a3::register_a3(reg);
}

fn register_a1(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_brewfest_giddyup",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::AfterEffectApply,
                Ah::OnEffectRemove,
                Ah::OnEffectPeriodic,
            ],
            handle_brewfest_giddyup,
        ),
    );
    reg.register_aura_script(
        "spell_brewfest_ram",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic, Ah::AfterEffectRemove],
            handle_brewfest_ram,
        ),
    );
    reg.register_aura_script(
        "spell_brewfest_ram_fatigue",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply], handle_brewfest_ram_fatigue),
    );
    reg.register_aura_script(
        "spell_brewfest_apple_trap",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectApply], handle_brewfest_apple_trap),
    );
    reg.register_aura_script(
        "spell_brewfest_exhausted_ram",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_brewfest_exhausted_ram),
    );
    reg.register_spell_script(
        "spell_brewfest_relay_race_intro_force_player_to_throw",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_relay_race_intro_force_throw),
    );
    reg.register_spell_script(
        "spell_brewfest_relay_race_turn_in",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_relay_race_turn_in),
    );
    reg.register_spell_script(
        "spell_brewfest_dismount_ram",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_dismount_ram),
    );
    reg.register_aura_script(
        "spell_brewfest_barker_bunny",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::AfterEffectRemove],
            handle_barker_bunny,
        ),
    );
    reg.register_spell_script(
        "spell_brewfest_mount_transformation",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_mount_transformation),
    );
}

/// Exact C++ `roll_chance_i(int chance)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0_i32..100_i32) < chance
}

/// Pick one uniform random element from a non-empty `u32` slice.
pub(super) fn pick_random_u32(values: &[u32]) -> u32 {
    values[rand::thread_rng().gen_range(0..values.len())]
}

fn pick_random_i32(values: &[i32]) -> i32 {
    values[rand::thread_rng().gen_range(0..values.len())]
}

/// Build a [`ScriptActionLikeCpp::CastSpell`] action from an `AuraScript` hook.
pub(super) fn aura_cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Push a default-mode [`ScriptActionLikeCpp::RemoveAura`] on an `AuraScript` context.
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

fn handle_giddyup_change(ctx: &mut AuraScriptCtxLikeCpp, owner_guid: ObjectGuid) {
    if !ctx.owner.has_aura(SPELL_RENTAL_RACING_RAM) && !ctx.owner.has_aura(SPELL_SWIFT_WORK_RAM) {
        aura_remove_default(ctx, owner_guid, ctx.spell_id);
        return;
    }
    if ctx.owner.has_aura(SPELL_EXHAUSTED_RAM) {
        return;
    }
    match ctx.stack_amount {
        1 => {
            aura_remove_default(ctx, owner_guid, SPELL_RAM_LEVEL_NEUTRAL);
            aura_remove_default(ctx, owner_guid, SPELL_RAM_CANTER);
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_RAM_TROT,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        6 => {
            aura_remove_default(ctx, owner_guid, SPELL_RAM_TROT);
            aura_remove_default(ctx, owner_guid, SPELL_RAM_GALLOP);
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_RAM_CANTER,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        11 => {
            aura_remove_default(ctx, owner_guid, SPELL_RAM_CANTER);
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_RAM_GALLOP,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
        }
        _ => {}
    }
    if ctx.remove_mode == AURA_REMOVE_BY_DEFAULT {
        aura_remove_default(ctx, owner_guid, SPELL_RAM_TROT);
        ctx.push_action(aura_cast_action(
            owner_guid,
            owner_guid,
            SPELL_RAM_LEVEL_NEUTRAL,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        ));
    }
}

/// `42924` - Giddyup! (`brewfest.cpp:45-98`).
fn handle_brewfest_giddyup(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply | AuraHookKindLikeCpp::OnEffectRemove => {
            handle_giddyup_change(ctx, owner_guid);
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: owner_guid,
                spell_id: ctx.spell_id,
                caster_filter: None,
                delta: -1,
            });
        }
        _ => {}
    }
}

fn dispatch_ram_periodic(ctx: &mut AuraScriptCtxLikeCpp, owner_guid: ObjectGuid, tick_number: i32) {
    let has_fatigue = ctx.owner.has_aura(SPELL_RAM_FATIGUE);
    match ctx.spell_id {
        SPELL_RAM_LEVEL_NEUTRAL => {
            if has_fatigue {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: owner_guid,
                    spell_id: SPELL_RAM_FATIGUE,
                    caster_filter: None,
                    delta: -4,
                });
            }
        }
        SPELL_RAM_TROT => {
            if has_fatigue {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: owner_guid,
                    spell_id: SPELL_RAM_FATIGUE,
                    caster_filter: None,
                    delta: -2,
                });
            }
            if tick_number == 4 {
                ctx.push_action(aura_cast_action(
                    owner_guid,
                    owner_guid,
                    SPELL_BREWFEST_QUEST_SPEED_BUNNY_GREEN,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                ));
            }
        }
        SPELL_RAM_CANTER => {
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_RAM_FATIGUE,
                TRIGGERED_FULL_MASK_LIKE_CPP,
            ));
            if tick_number == 8 {
                ctx.push_action(aura_cast_action(
                    owner_guid,
                    owner_guid,
                    SPELL_BREWFEST_QUEST_SPEED_BUNNY_YELLOW,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                ));
            }
        }
        SPELL_RAM_GALLOP => {
            if has_fatigue {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: owner_guid,
                    spell_id: SPELL_RAM_FATIGUE,
                    caster_filter: None,
                    delta: 4,
                });
            } else {
                ctx.push_action(ScriptActionLikeCpp::AddAura {
                    caster: owner_guid,
                    target: owner_guid,
                    spell_id: SPELL_RAM_FATIGUE,
                    duration_ms: None,
                    stacks: Some(5),
                });
            }
            if tick_number == 8 {
                ctx.push_action(aura_cast_action(
                    owner_guid,
                    owner_guid,
                    SPELL_BREWFEST_QUEST_SPEED_BUNNY_RED,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                ));
            }
        }
        _ => {}
    }
}

/// `43310` / `42992` / `42993` / `42994` - Ram speed levels (`brewfest.cpp:100-152`).
fn handle_brewfest_ram(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    if hook == AuraHookKindLikeCpp::AfterEffectRemove {
        cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        return;
    }
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic {
        return;
    }
    let tick_number = ctx.with_runtime_state_mut(|st| {
        st.i32_slots[0] = st.i32_slots[0].saturating_add(1);
        st.i32_slots[0]
    });
    if ctx.owner.has_aura(SPELL_EXHAUSTED_RAM) {
        return;
    }
    dispatch_ram_periodic(ctx, owner_guid, tick_number);
}

/// `43052` - Ram Fatigue (`brewfest.cpp:154-177`).
fn handle_brewfest_ram_fatigue(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() || ctx.stack_amount != RAM_FATIGUE_EXHAUSTION_STACKS {
        return;
    }
    for spell_id in [
        SPELL_RAM_LEVEL_NEUTRAL,
        SPELL_RAM_TROT,
        SPELL_RAM_CANTER,
        SPELL_RAM_GALLOP,
        SPELL_GIDDYUP,
    ] {
        aura_remove_default(ctx, owner_guid, spell_id);
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_EXHAUSTED_RAM,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    ));
}

/// `43450` - Brewfest - apple trap - friendly DND (`brewfest.cpp:179-191`).
fn handle_brewfest_apple_trap(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectApply || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    aura_remove_default(ctx, owner_guid, SPELL_RAM_FATIGUE);
}

/// `43332` - Exhausted Ram (`brewfest.cpp:193-206`).
fn handle_brewfest_exhausted_ram(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    ctx.push_action(aura_cast_action(
        owner_guid,
        owner_guid,
        SPELL_RAM_LEVEL_NEUTRAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    ));
}

/// `43714` - Brewfest - Relay Race - Intro - Force - Player to throw - DND
/// (`brewfest.cpp:208-223`).
fn handle_relay_race_intro_force_throw(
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
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| u32::try_from(ctx.effect_value).ok().filter(|&id| id > 0))
        .or_else(|| {
            u32::try_from(ctx.state.i32_slots[0])
                .ok()
                .filter(|&id| id > 0)
        });
    let Some(trigger_spell) = trigger_spell else {
        return;
    };
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: target_guid,
        target: ObjectGuid::EMPTY,
        spell_id: trigger_spell,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP
            & !TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
        bp: [None; 3],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

/// `43755` - Brewfest - Daily - Relay Race - Player - Increase Mount Duration - DND
/// (`brewfest.cpp:225-243`).
fn handle_relay_race_turn_in(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some((target_guid, has_swift_work_ram)) = ctx.target.as_ref().and_then(|target| {
        (!target.guid.is_empty()).then(|| (target.guid, target.has_aura(SPELL_SWIFT_WORK_RAM)))
    }) else {
        return;
    };
    if !has_swift_work_ram {
        return;
    }
    let current_ms = ctx.state.i32_slots[0].max(0);
    let new_duration_ms = current_ms.saturating_add(RELAY_RACE_DURATION_BONUS_MS);
    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
        target: target_guid,
        spell_id: SPELL_SWIFT_WORK_RAM,
        caster_filter: None,
        duration_ms: new_duration_ms,
        refresh_max: false,
    });
    let caster_guid = ctx.caster.guid;
    if !caster_guid.is_empty() {
        ctx.cast_triggered(caster_guid, target_guid, SPELL_RELAY_RACE_TURN_IN);
    }
}

/// `43876` - Dismount Ram (`brewfest.cpp:245-257`).
fn handle_dismount_ram(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster_guid,
        spell_id: SPELL_RENTAL_RACING_RAM,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `43259`..=`43262` - Brewfest - Barker Bunny 1..4 (`brewfest.cpp:294-335`).
fn handle_barker_bunny(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    if hook == AuraHookKindLikeCpp::AfterEffectRemove {
        cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        return;
    }
    if hook != AuraHookKindLikeCpp::OnEffectApply || !ctx.owner.is_player {
        return;
    }
    let flags = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid)
        .map_or(0, |st| st.flag_bits);
    let mut broadcast_text_id = 0_i32;

    if ctx.amount == QUEST_BARK_FOR_DROHNS_DISTILLERY || (flags & BARKER_QUEST_DROHN_BIT) != 0 {
        broadcast_text_id = pick_random_i32(&SAY_DROHN_DISTILLERY);
    }
    if ctx.amount == QUEST_BARK_FOR_TCHALIS_VOODOO_BREWERY || (flags & BARKER_QUEST_TCHALI_BIT) != 0
    {
        broadcast_text_id = pick_random_i32(&SAY_TCHALIS_VOODOO);
    }
    if ctx.amount == QUEST_BARK_BARLEYBREW || (flags & BARKER_QUEST_BARLEYBREW_BIT) != 0 {
        broadcast_text_id = pick_random_i32(&SAY_BARLEYBREW);
    }
    if ctx.amount == QUEST_BARK_FOR_THUNDERBREWS || (flags & BARKER_QUEST_THUNDERBREWS_BIT) != 0 {
        broadcast_text_id = pick_random_i32(&SAY_THUNDERBREWS);
    }

    if broadcast_text_id != 0 {
        ctx.with_runtime_state_mut(|st| {
            st.i32_slots[0] = broadcast_text_id;
            st.i32_slots[1] = i32::from(ChatMsg::Say as u8);
            st.guid_slots[0] = Some(owner_guid);
            st.flag_bits |= BARKER_TALK_EMITTED_BIT;
        });
    }
}

/// `49357` / `52845` - Brewfest Mount Transformation (`brewfest.cpp:347-395`).
fn handle_mount_transformation(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || !ctx.caster.is_player
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let is_mounted = (ctx.state.flag_bits & MOUNT_TRANSFORM_IS_MOUNTED_BIT) != 0
        || ctx.caster.has_aura(aura_types::SPELL_AURA_MOUNTED as u32)
        || ctx.caster.has_aura(SPELL_MOUNT_RAM_100)
        || ctx.caster.has_aura(SPELL_MOUNT_RAM_60)
        || ctx.caster.has_aura(SPELL_MOUNT_KODO_100)
        || ctx.caster.has_aura(SPELL_MOUNT_KODO_60);
    if !is_mounted {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let is_horde = ctx.caster.team_is_horde;
    let is_epic_speed = ctx.state.f32_slots[0] >= 2.0_f32
        || (ctx.state.flag_bits & MOUNT_TRANSFORM_EPIC_SPEED_BIT) != 0
        || ctx.caster.has_aura(SPELL_MOUNT_RAM_100)
        || ctx.caster.has_aura(SPELL_MOUNT_KODO_100);

    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
        target: caster_guid,
        aura_type: aura_types::SPELL_AURA_MOUNTED as u16,
    });
    let mount_spell = match ctx.spell_id {
        SPELL_BREWFEST_MOUNT_TRANSFORM => match (is_horde, is_epic_speed) {
            (false, true) => SPELL_MOUNT_RAM_100,
            (false, false) => SPELL_MOUNT_RAM_60,
            (true, true) => SPELL_MOUNT_KODO_100,
            (true, false) => SPELL_MOUNT_KODO_60,
        },
        SPELL_BREWFEST_MOUNT_TRANSFORM_REVERSE => match (is_horde, is_epic_speed) {
            (true, true) => SPELL_MOUNT_RAM_100,
            (true, false) => SPELL_MOUNT_RAM_60,
            (false, true) => SPELL_MOUNT_KODO_100,
            (false, false) => SPELL_MOUNT_KODO_60,
        },
        _ => return,
    };
    ctx.cast_triggered(caster_guid, caster_guid, mount_spell);
}
