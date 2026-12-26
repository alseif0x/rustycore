// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest Shard A (`p255-silverpine-a`) non-spell `WorldScript`
//! ports from `TrinityCore` 3.4.3 `zone_silverpine_forest.cpp` (part 2 of 4):
//! Grand Executor Mortuus ("The Warchief Cometh"), Worgen Renegade, and
//! Forsaken Trooper.

use wow_constants::unit::NPCFlags1;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp, cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};

use super::silverpine_a1::{
    REACT_AGGRESSIVE, SUM_TIMED, near_actor, p_anim_kit, p_cast, p_despawn, p_face_obj, p_move,
    p_note, p_react, p_set_facing, p_summon, p_talk, p_walk, p_wp, pos4, sched,
};

// ---- Quest: The Warchief Cometh (`zone_silverpine_forest.cpp:245-921`) ----
const QUEST_THE_WARCHIEF_COMETH: u32 = 26_965;
const NPC_SYLVANAS_COMETH: u32 = 44_365;
const NPC_AGATHA_COMETH: u32 = 44_608;
const NPC_PORTAL_ORGRIMMAR: u32 = 44_630;
const NPC_GARROSH_COMETH: u32 = 44_629;
const NPC_CROMUSH_COMETH: u32 = 44_640;
const NPC_HELLSCREAM_ELITE_COMETH: u32 = 44_636;
const SPELL_RAISE_FORSAKEN_COMETH: u32 = 83_173;
const SPELL_AIR_REVENANT_ENTRANCE: u32 = 55_761;
const SPELL_SIMPLE_TELEPORT: u32 = 12_980;
const SPELL_WELCOME_TO_SILVERPINE_CREDIT: u32 = 83_384;
const ACTION_START_SCENE_COMETH: i32 = 1;
const EVENT_START_SCENE_COMETH: u32 = 1;
const EVENT_SUMMON_PORTAL_COMETH: u32 = 2;
const EVENT_SUMMON_GARROSH_COMETH: u32 = 3;
const EVENT_AGATHA_RAISE: u32 = 4;
const EVENT_SCENE_TALK_COMETH: u32 = 9;
const PATH_CROMUSH: u32 = 3_571_216;
const PATH_GARROSH: u32 = 3_570_320;
const POINT_AGATHA_PRE_RISE: u32 = 1;
const POINT_AGATHA_RISE: u32 = 2;
const POINT_AGATHA_PRE_RESET: u32 = 3;
const POINT_AGATHA_RESET: u32 = 4;
const ANIMKIT_GENERAL_1: u32 = 609;
const ANIMKIT_SYLV_1: u32 = 595;
const ANIMKIT_SYLV_2: u32 = 606;
const ANIMKIT_GARROSH_1: u32 = 662;
const ANIMKIT_GARROSH_2: u32 = 595;

// ---- Worgen Renegade (`zone_silverpine_forest.cpp:1205-1259`) ----
const SPELL_KILL_ME_AURA: u32 = 84_181;
const SPELL_FLURRY_OF_CLAWS: u32 = 80_365;
const EVENT_FLURRY_OF_CLAWS: u32 = 1;

// ---- Forsaken Trooper (`zone_silverpine_forest.cpp:1280-1334`) ----
const SPELL_CLEAVE: u32 = 19_983;
const EVENT_CLEAVE: u32 = 1;
const TALK_TROOPER_RESET: u8 = 0;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const ORGRIMMAR_PORTAL_COORDS: &[f32] = &[
    1358.62, 1054.72, 53.1200, 0.0, 1393.27, 1021.20, 53.2225, 0.0, 1404.71, 1063.73, 60.5617, 0.0,
];

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const HELLSCREAM_ELITE_COORDS: &[f32] = &[
    1387.90, 1029.71, 53.21853, 2.827433, 1389.79, 1024.51, 53.20833, 2.827433, 1388.05, 1026.91,
    53.20833, 2.827433, 1388.16, 1020.88, 53.25523, 2.827433, 1385.79, 1025.99, 53.22593, 2.827433,
    1386.69, 1023.26, 53.24393, 2.827433, 1384.33, 1022.04, 53.28123, 2.827433, 1391.10, 1027.73,
    53.20483, 2.827433, 1359.10, 1046.55, 52.97053, 5.253441, 1360.89, 1051.81, 53.19793, 5.253441,
    1360.75, 1048.84, 53.12893, 5.253441, 1364.43, 1053.62, 53.29343, 5.253441, 1363.08, 1048.15,
    53.22223, 5.253441, 1364.08, 1050.84, 53.29163, 5.253441, 1366.69, 1050.31, 53.34203, 5.253441,
    1357.85, 1050.12, 52.99823, 5.253441,
];

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const GARROSH_POS: [f32; 4] = [1402.45, 1061.62, 60.56173, 3.926991];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const GARROSH_JUMP_POS: [f32; 4] = [1378.65, 1044.23, 53.8389, 5.51524];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const CROMUSH_POS: [f32; 4] = [1404.71, 1063.73, 60.5617, 2.827433];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const AGATHA_PRE_RISE_POS: [f32; 4] = [1364.02, 1028.54, 66.99143, 0.0];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const AGATHA_RISE_POS: [f32; 4] = [1368.65, 1032.19, 63.3033, 0.0];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const AGATHA_PRE_RESET_POS: [f32; 4] = [1364.02, 1028.54, 55.9914, 0.855211];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const AGATHA_RESET_POS: [f32; 4] = [1364.02, 1028.54, 58.1319, 0.7155];

// Mortuus `guid_slots`: 0 = Garrosh, 1 = Cromush, 2 = Sylvanas, 3 = Agatha.
#[derive(Clone, Copy)]
struct ComethStep {
    ev: u32,
    actor: usize,
    face_orient: Option<f32>,
    face_actor: Option<usize>,
    anim_kit: Option<u32>,
    talk_id: Option<u8>,
    next_ev: u32,
    next_ms: u32,
}

const fn ct(ev: u32, actor: usize, tid: u8, next_ev: u32, next_ms: u32) -> ComethStep {
    ComethStep {
        ev,
        actor,
        face_orient: None,
        face_actor: None,
        anim_kit: None,
        talk_id: Some(tid),
        next_ev,
        next_ms,
    }
}

const fn cf(
    ev: u32,
    actor: usize,
    orient: f32,
    tid: Option<u8>,
    next_ev: u32,
    next_ms: u32,
) -> ComethStep {
    ComethStep {
        ev,
        actor,
        face_orient: Some(orient),
        face_actor: None,
        anim_kit: None,
        talk_id: tid,
        next_ev,
        next_ms,
    }
}

const fn ca(ev: u32, actor: usize, kit: u32, tid: u8, next_ev: u32, next_ms: u32) -> ComethStep {
    ComethStep {
        ev,
        actor,
        face_orient: None,
        face_actor: None,
        anim_kit: Some(kit),
        talk_id: Some(tid),
        next_ev,
        next_ms,
    }
}

const fn cfa(
    ev: u32,
    actor: usize,
    orient: f32,
    kit: u32,
    tid: u8,
    next_ev: u32,
    next_ms: u32,
) -> ComethStep {
    ComethStep {
        ev,
        actor,
        face_orient: Some(orient),
        face_actor: None,
        anim_kit: Some(kit),
        talk_id: Some(tid),
        next_ev,
        next_ms,
    }
}

const fn coa(
    ev: u32,
    actor: usize,
    face_actor: usize,
    kit: u32,
    tid: u8,
    next_ev: u32,
    next_ms: u32,
) -> ComethStep {
    ComethStep {
        ev,
        actor,
        face_orient: None,
        face_actor: Some(face_actor),
        anim_kit: Some(kit),
        talk_id: Some(tid),
        next_ev,
        next_ms,
    }
}

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const COMETH_STEPS: &[ComethStep] = &[
    ct(9, 2, 0, 10, 4_500),
    cf(10, 2, 0.808979, Some(1), 11, 3_500),
    cf(12, 2, 3.924652, None, 13, 1_000),
    coa(13, 0, 2, ANIMKIT_GARROSH_1, 0, 14, 12_000),
    cf(14, 0, 3.9444442, Some(1), 15, 7_000),
    cf(15, 2, 2.4260077, Some(2), 16, 5_000),
    cfa(16, 2, 3.7350047, ANIMKIT_SYLV_1, 3, 17, 16_000),
    ct(17, 2, 4, 18, 4_000),
    ct(18, 0, 2, 19, 3_000),
    ct(19, 2, 5, 20, 6_000),
    ct(20, 2, 6, 21, 6_000),
    ca(21, 2, ANIMKIT_SYLV_2, 7, 22, 9_000),
    ct(22, 2, 8, EVENT_AGATHA_RAISE, 3_000),
    ct(23, 1, 0, 24, 3_500),
    ca(25, 2, ANIMKIT_GENERAL_1, 9, 26, 10_000),
    ct(26, 0, 4, 27, 6_000),
    ct(27, 0, 5, 28, 6_000),
    ct(28, 2, 10, 29, 5_000),
    cf(29, 0, 5.51524, Some(6), 30, 4_500),
    ca(31, 0, ANIMKIT_GARROSH_2, 7, 32, 14_000),
    cfa(33, 0, 5.6199603, ANIMKIT_GARROSH_2, 8, 34, 8_500),
];

fn mortuus_run_table_step(me: ObjectGuid, a: &mut Vec<Act>, g: [ObjectGuid; 4], step: ComethStep) {
    let spk = g[step.actor];
    if spk.is_empty() {
        return;
    }
    if let Some(o) = step.face_orient {
        p_set_facing(a, spk, o);
    }
    if let Some(fi) = step.face_actor
        && !g[fi].is_empty()
    {
        p_face_obj(a, spk, g[fi]);
    }
    if let Some(kit) = step.anim_kit {
        p_anim_kit(a, spk, kit);
    }
    if let Some(tid) = step.talk_id {
        p_talk(a, spk, tid, None);
    }
    sched(me, step.next_ev, step.next_ms);
}

fn mortuus_run_summons_and_agatha(
    me: ObjectGuid,
    a: &mut Vec<Act>,
    agatha: ObjectGuid,
    summons: &[ObjectGuid],
    ev: u32,
) {
    match ev {
        EVENT_START_SCENE_COMETH => with_state(me, |st| {
            st.schedule_event(EVENT_SCENE_TALK_COMETH, 1_000);
            st.schedule_event(EVENT_SUMMON_PORTAL_COMETH, 4_000);
            st.schedule_event(EVENT_SUMMON_GARROSH_COMETH, 7_500);
        }),
        EVENT_SUMMON_PORTAL_COMETH => {
            for c in ORGRIMMAR_PORTAL_COORDS.chunks_exact(4) {
                let p = Position::new(c[0], c[1], c[2], c[3]);
                p_summon(a, me, NPC_PORTAL_ORGRIMMAR, p, 300_000, SUM_TIMED);
            }
            for &sg in summons {
                if sg.entry() == NPC_PORTAL_ORGRIMMAR {
                    p_cast(a, sg, sg, SPELL_AIR_REVENANT_ENTRANCE, false);
                }
            }
        }
        EVENT_SUMMON_GARROSH_COMETH => {
            for c in HELLSCREAM_ELITE_COORDS.chunks_exact(4) {
                let p = Position::new(c[0], c[1], c[2], c[3]);
                p_summon(a, me, NPC_HELLSCREAM_ELITE_COMETH, p, 300_000, SUM_TIMED);
            }
            p_summon(
                a,
                me,
                NPC_GARROSH_COMETH,
                pos4(GARROSH_POS),
                300_000,
                SUM_TIMED,
            );
            p_summon(
                a,
                me,
                NPC_CROMUSH_COMETH,
                pos4(CROMUSH_POS),
                300_000,
                SUM_TIMED,
            );
        }
        EVENT_AGATHA_RAISE if !agatha.is_empty() => {
            p_move(a, agatha, POINT_AGATHA_PRE_RISE, pos4(AGATHA_PRE_RISE_POS));
            sched(me, EVENT_AGATHA_RAISE + 1, 2_500);
        }
        5 if !agatha.is_empty() => {
            p_walk(a, agatha, true);
            p_move(a, agatha, POINT_AGATHA_RISE, pos4(AGATHA_RISE_POS));
            sched(me, EVENT_AGATHA_RAISE + 2, 6_000);
        }
        6 if !agatha.is_empty() => {
            p_cast(a, agatha, agatha, SPELL_RAISE_FORSAKEN_COMETH, false);
            sched(me, EVENT_AGATHA_RAISE + 3, 10_000);
        }
        7 if !agatha.is_empty() => {
            p_move(
                a,
                agatha,
                POINT_AGATHA_PRE_RESET,
                pos4(AGATHA_PRE_RESET_POS),
            );
            sched(me, 23, 750);
        }
        8 if !agatha.is_empty() => {
            p_move(a, agatha, POINT_AGATHA_RESET, pos4(AGATHA_RESET_POS));
            sched(me, 25, 1_000);
        }
        _ => {}
    }
}

fn mortuus_run_special(
    me: ObjectGuid,
    a: &mut Vec<Act>,
    g: [ObjectGuid; 4],
    summons: &[ObjectGuid],
    ev: u32,
) {
    let [garrosh, cromush, _, agatha] = g;
    match ev {
        1..=8 => mortuus_run_summons_and_agatha(me, a, agatha, summons, ev),
        11 if !garrosh.is_empty() => {
            p_move(a, garrosh, 0, pos4(GARROSH_JUMP_POS));
            p_note(
                a,
                "move_jump",
                format!("target={garrosh} speed_xy=15.595897 speed_z=15.595897"),
            );
            sched(me, 12, 2_500);
        }
        24 if !garrosh.is_empty() => {
            p_anim_kit(a, garrosh, ANIMKIT_GENERAL_1);
            p_talk(a, garrosh, 3, None);
            if !agatha.is_empty() {
                p_walk(a, agatha, false);
            }
            sched(me, 8, 12_000);
        }
        30 if !garrosh.is_empty() && !cromush.is_empty() => {
            p_face_obj(a, garrosh, cromush);
            sched(me, 31, 500);
        }
        32 if !cromush.is_empty() => {
            p_talk(a, cromush, 1, None);
            if !garrosh.is_empty() {
                p_face_obj(a, cromush, garrosh);
                sched(me, 33, 2_500);
            }
        }
        34 if !garrosh.is_empty() => {
            p_cast(
                a,
                garrosh,
                garrosh,
                SPELL_WELCOME_TO_SILVERPINE_CREDIT,
                true,
            );
            p_wp(a, garrosh, PATH_GARROSH);
            sched(me, 35, 9_000);
        }
        35 => {
            for &sg in summons {
                p_cast(a, sg, sg, SPELL_SIMPLE_TELEPORT, false);
            }
            sched(me, 36, 500);
        }
        36 => {
            for &sg in summons {
                p_despawn(a, sg, 0);
            }
            with_state(me, WorldScriptEntityStateLikeCpp::reset);
        }
        _ => {}
    }
}

fn mortuus_start_scene(ctx: &Ctx) {
    let me = ctx.creature.guid;
    let live_sylv = near_actor(ctx, 100.0, |a| {
        a.is_creature && a.is_alive && a.entry == NPC_SYLVANAS_COMETH
    })
    .map(|a| a.guid);
    let live_agatha = near_actor(ctx, 100.0, |a| {
        a.is_creature && a.is_alive && a.entry == NPC_AGATHA_COMETH
    })
    .map(|a| a.guid);
    with_state(me, |st| {
        st.set_flag(0, true);
        if let Some(g) = live_sylv {
            st.guid_slots[2] = g;
        }
        if let Some(g) = live_agatha {
            st.guid_slots[3] = g;
        }
        if !st.guid_slots[2].is_empty() && !st.guid_slots[3].is_empty() {
            st.schedule_event(EVENT_START_SCENE_COMETH, 250);
        }
    });
}

fn mortuus_just_summoned(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some((sg, se)) = ctx.actor.as_ref().map(|a| {
        (
            a.guid,
            if a.entry != 0 {
                a.entry
            } else {
                a.guid.entry()
            },
        )
    }) else {
        return;
    };
    with_state(me, |st| {
        let _ = st.track_guid_once(sg);
        if se == NPC_GARROSH_COMETH {
            st.guid_slots[0] = sg;
        } else if se == NPC_CROMUSH_COMETH {
            st.guid_slots[1] = sg;
        }
    });
    let a = &mut ctx.actions;
    match se {
        NPC_GARROSH_COMETH | NPC_HELLSCREAM_ELITE_COMETH => {
            p_cast(a, sg, sg, SPELL_SIMPLE_TELEPORT, false);
        }
        NPC_PORTAL_ORGRIMMAR => p_cast(a, sg, sg, SPELL_AIR_REVENANT_ENTRANCE, false),
        NPC_CROMUSH_COMETH => {
            let flag = NPCFlags1::QUEST_GIVER.bits();
            p_note(a, "remove_npc_flag", format!("target={sg} flag={flag}"));
            p_wp(a, sg, PATH_CROMUSH);
        }
        _ => {}
    }
}

/// C++ `npc_silverpine_grand_executor_mortuus` (`zone_silverpine_forest.cpp:357-921`).
fn mortuus_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, WorldScriptEntityStateLikeCpp::reset),
        CH::QuestAccept if ctx.quest_id == QUEST_THE_WARCHIEF_COMETH => {
            if !with_state(me, |st| st.has_flag(0)) {
                mortuus_start_scene(ctx);
            }
        }
        CH::DoAction if ctx.action_id == ACTION_START_SCENE_COMETH => mortuus_start_scene(ctx),
        CH::JustSummoned => mortuus_just_summoned(ctx),
        CH::MoveInLineOfSight => {
            if let Some((sg, se)) = near_actor(ctx, 100.0, |a| {
                a.is_creature
                    && a.is_alive
                    && matches!(a.entry, NPC_SYLVANAS_COMETH | NPC_AGATHA_COMETH)
            })
            .map(|a| (a.guid, a.entry))
            {
                with_state(me, |st| {
                    st.guid_slots[if se == NPC_SYLVANAS_COMETH { 2 } else { 3 }] = sg;
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let key = if ctx.data_id != 0 {
                ctx.data_id
            } else {
                ctx.data_guid.entry()
            };
            let slot = match key {
                NPC_GARROSH_COMETH => Some(0),
                NPC_CROMUSH_COMETH => Some(1),
                NPC_SYLVANAS_COMETH => Some(2),
                NPC_AGATHA_COMETH => Some(3),
                _ => None,
            };
            if let Some(i) = slot {
                with_state(me, |st| st.guid_slots[i] = ctx.data_guid);
            }
        }
        CH::UpdateAi => {
            let (due, g, summons) = with_state(me, |st| {
                (
                    st.update_events(ctx.diff_ms),
                    st.guid_slots,
                    st.tracked_guids.clone(),
                )
            });
            let a = &mut ctx.actions;
            for ev in due {
                if let Some(&step) = COMETH_STEPS.iter().find(|s| s.ev == ev) {
                    mortuus_run_table_step(me, a, g, step);
                } else {
                    mortuus_run_special(me, a, g, &summons, ev);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn resolve_victim(ctx: &Ctx, cached: ObjectGuid) -> Option<ObjectGuid> {
    ctx.actor
        .as_ref()
        .map(|a| a.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| (!cached.is_empty()).then_some(cached))
}

/// C++ `npc_silverpine_worgen_renegade` (`zone_silverpine_forest.cpp:1215-1259`).
fn worgen_renegade_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => with_state(me, |st| st.set_flag(0, true)),
        CH::Reset => {
            let is_summon = ctx.creature.owner_guid.is_some_and(|g| !g.is_empty())
                || with_state(me, |st| st.has_flag(0));
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = ObjectGuid::EMPTY;
            });
            let a = &mut ctx.actions;
            if is_summon {
                p_cast(a, me, me, SPELL_KILL_ME_AURA, false);
            }
            p_react(a, me, REACT_AGGRESSIVE);
        }
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[0] = v;
                st.schedule_event(EVENT_FLURRY_OF_CLAWS, 3_000);
            });
        }
        CH::UpdateAi if ctx.creature.in_combat => {
            let (due, cached) = with_state(me, |st| {
                let evs = st.update_events(ctx.diff_ms);
                if evs.contains(&EVENT_FLURRY_OF_CLAWS) {
                    st.schedule_event(EVENT_FLURRY_OF_CLAWS, rng_range(15_000, 18_000));
                }
                (evs, st.guid_slots[0])
            });
            if due.contains(&EVENT_FLURRY_OF_CLAWS)
                && let Some(v) = resolve_victim(ctx, cached)
            {
                p_cast(&mut ctx.actions, me, v, SPELL_FLURRY_OF_CLAWS, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_forsaken_trooper` (`zone_silverpine_forest.cpp:1292-1334`).
fn forsaken_trooper_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = ObjectGuid::EMPTY;
            });
            if rng_range(0, 1) != 0 {
                p_talk(&mut ctx.actions, me, TALK_TROOPER_RESET, None);
            }
        }
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[0] = v;
                st.schedule_event(EVENT_CLEAVE, rng_range(5_000, 8_000));
            });
        }
        CH::UpdateAi if ctx.creature.in_combat => {
            let (due, cached) = with_state(me, |st| {
                let evs = st.update_events(ctx.diff_ms);
                if evs.contains(&EVENT_CLEAVE) {
                    st.schedule_event(EVENT_CLEAVE, rng_range(5_000, 8_000));
                }
                (evs, st.guid_slots[0])
            });
            if due.contains(&EVENT_CLEAVE)
                && let Some(v) = resolve_victim(ctx, cached)
            {
                p_cast(&mut ctx.actions, me, v, SPELL_CLEAVE, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Mortuus, Worgen Renegade, and Forsaken Trooper into `reg`.
pub(super) fn register_silverpine_a2(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, IsSummonedBy as Is, JustEngagedWith as Je,
        JustSummoned as Js, MoveInLineOfSight as Los, QuestAccept as Qa, Reset as Rs,
        SetGuidData as Sg, UpdateAi as Ua,
    };
    reg.register_creature_script(
        "npc_silverpine_grand_executor_mortuus",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Qa, Da, Js, Los, Sg, Ua, Cr], mortuus_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_worgen_renegade",
        CreatureScriptHandlerLikeCpp::new(&[Is, Rs, Je, Ua, Cr], worgen_renegade_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_forsaken_trooper",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Je, Ua, Cr], forsaken_trooper_ai),
    );
}
