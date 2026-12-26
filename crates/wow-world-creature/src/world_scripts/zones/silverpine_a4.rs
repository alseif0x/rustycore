// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest Shard A (`p255-silverpine-a`) non-spell `WorldScript`
//! ports from `TrinityCore` 3.4.3 `zone_silverpine_forest.cpp` (part 4 of 4):
//! Armoire, `at_silverpine_forsaken_rear_guard`, "Salty" Rocka, Apothecary
//! Wormcrud, and Admiral Hatchet.

use wow_constants::unit::UnitFlags;
use wow_core::ObjectGuid;

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_2d_like_cpp as dist_2d,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp,
    AreaTriggerScriptHandlerLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};

use super::silverpine_a1::{
    ACTION_RANE_JUMP_DEATH, NPC_DEATHSTALKER_RANE_YORICK, NPC_LORD_DARIUS_CROWLEY,
    NPC_PACKLEADER_IVAR_BLOODFANG, PATH_BLOODFANG_EXIT, PATH_CROWLEY_EXIT,
    QUEST_WAITING_TO_EXSANGUINATE, SPELL_CANCEL_SUMMON_YORICK, SPELL_HIDDEN_IN_ARMOIRE,
    SPELL_STEALTH, near_actor, p_anim_kit, p_cast, p_despawn, p_emote, p_face_obj, p_note,
    p_rm_aura, p_set_facing, p_talk, p_uflags, p_walk, p_wp, sched,
};

// ---- Waiting to Exsanguinate Armoire (`zone_silverpine_forest.cpp:1859-2514`) ----
const SPELL_SUMMON_CROWLEY_BLOODFANG_MASTER: u32 = 83_762;
const SPELL_ARMOIRE_CAMERA_ON_CROWLEY: u32 = 83_763;
const SPELL_ARMOIRE_CAMERA_ON_BLOODFANG: u32 = 83_764;
const SPELL_RIDE_REVERSE_CAST_EXSANGUINATE: u32 = 83_781;
const SPELL_EJECT_PASSENGER_01: u32 = 80_743;
const SPELL_KILL_CREDIT_YORICK: u32 = 83_786;
const EVENT_START_SCENE_EXSANGUINATE: u32 = 1;
const EVENT_FINISH_SCENE_EXSANGUINATE: u32 = 40;
const PATH_CROWLEY_ENTER: u32 = 3_590_640;
const PATH_BLOODFANG_ENTER: u32 = 3_590_720;
const PATH_BLOODFANG_NEAR_YORICK: u32 = 3_590_728;
const PATH_BLOODFANG_WITH_YORICK: u32 = 3_590_736;
const EMOTE_ONESHOT_TALK: u32 = 1;
const EMOTE_ONESHOT_EXCLAMATION: u32 = 5;
const EMOTE_ONESHOT_ROAR: u32 = 15;
const EMOTE_ONESHOT_POINT: u32 = 25;
const EMOTE_ONESHOT_YES: u32 = 273;

// ---- Salty Rocka (`zone_silverpine_forest.cpp:2578-2770`) ----
const NPC_SALTY_GORGAR: u32 = 45_497;
const EVENT_ROCKA_CHECK_CONVERSATION: u32 = 1;
const EVENT_ROCKA_CHOOSE_CONVERSATION: u32 = 2;
const EVENT_ROCKA_CONVERSATION_COOLDOWN: u32 = 3;
const EVENT_ROCKA_TALK: u32 = 10;

// ---- Forsaken Rear Guard AT (`zone_silverpine_forest.cpp:2772-2816`) ----
const QUEST_LOST_IN_THE_DARKNESS: u32 = 27_093;
const QUEST_DEEPER_INTO_DARKNESS: u32 = 27_094;
const QUEST_ITS_ONLY_POISONOUS: u32 = 27_088;
const NPC_ADMIRAL_HATCHET: u32 = 44_916;
const NPC_APOTHECARY_WORMCRUD: u32 = 44_912;
const ACTION_HATCHET_START_CONVERSATION: i32 = 1;
const ACTION_WORMCRUD_START_CONVERSATION: i32 = 2;

// ---- Apothecary Wormcrud (`zone_silverpine_forest.cpp:2818-2935`) ----
const NPC_DRUNKEN_ORC_SEA_DOG: u32 = 44_913;
const EVENT_WORMCRUD_CONVERSATION_COOLDOWN: u32 = 3;
const EVENT_WORMCRUD_TALK: u32 = 4;

// ---- Admiral Hatchet (`zone_silverpine_forest.cpp:2937-3077`) ----
const QUEST_STEEL_THUNDER: u32 = 27_069;
const NPC_WARLORD_TOROK: u32 = 44_917;
const SPELL_SUMMON_ORC_SEA_PUP: u32 = 83_839;
const SPELL_SEA_PUP_TRIGGER: u32 = 83_865;
const SPELL_DESPAWN_ALL_SUMMONS_LOST_IN_DARKNESS: u32 = 83_935;
const EVENT_HATCHET_CONVERSATION_COOLDOWN: u32 = 2;
const EVENT_HATCHET_TALK: u32 = 3;
const ANIMKIT_TOROK: u32 = 594;

// Armoire `guid_slots`: 0 = summoner, 1 = yorick, 2 = crowley, 3 = bloodfang.
#[derive(Clone, Copy)]
enum ArmoireKind {
    Camera(u32),
    Talk(usize, u8, Option<f32>),
    Emote(usize, u32),
    Face(usize, f32),
    Path(usize, u32),
}

#[derive(Clone, Copy)]
struct ArmoireStep(u32, ArmoireKind, u32, u32);

const fn a_cam(ev: u32, sp: u32, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Camera(sp), nx, ms)
}
const fn a_talk(ev: u32, ac: usize, tid: u8, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Talk(ac, tid, None), nx, ms)
}
const fn a_ftalk(ev: u32, ac: usize, o: f32, tid: u8, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Talk(ac, tid, Some(o)), nx, ms)
}
const fn a_em(ev: u32, ac: usize, em: u32, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Emote(ac, em), nx, ms)
}
const fn a_face(ev: u32, ac: usize, o: f32, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Face(ac, o), nx, ms)
}
const fn a_path(ev: u32, ac: usize, path: u32, nx: u32, ms: u32) -> ArmoireStep {
    ArmoireStep(ev, ArmoireKind::Path(ac, path), nx, ms)
}

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const ARMOIRE_STEPS: &[ArmoireStep] = &[
    a_talk(4, 2, 0, 33, 3_900),
    a_cam(33, SPELL_ARMOIRE_CAMERA_ON_BLOODFANG, 5, 2_500),
    a_talk(5, 3, 0, 6, 3_100),
    a_em(6, 3, EMOTE_ONESHOT_POINT, 34, 4_800),
    a_cam(34, SPELL_ARMOIRE_CAMERA_ON_CROWLEY, 7, 2_500),
    a_talk(7, 2, 1, 8, 3_500),
    a_em(8, 2, EMOTE_ONESHOT_EXCLAMATION, 9, 5_400),
    a_talk(9, 2, 2, 10, 3_100),
    a_em(10, 2, EMOTE_ONESHOT_TALK, 35, 3_550),
    a_cam(35, SPELL_ARMOIRE_CAMERA_ON_BLOODFANG, 11, 2_500),
    a_talk(11, 3, 1, 12, 3_800),
    a_talk(12, 3, 2, 13, 2_400),
    a_talk(13, 3, 3, 14, 3_900),
    a_em(14, 3, EMOTE_ONESHOT_TALK, 36, 4_450),
    a_cam(36, SPELL_ARMOIRE_CAMERA_ON_CROWLEY, 15, 3_000),
    a_talk(15, 2, 3, 37, 1_900),
    a_cam(37, SPELL_ARMOIRE_CAMERA_ON_BLOODFANG, 16, 2_500),
    a_talk(16, 3, 4, 27, 2_300),
    a_face(27, 3, 0.6457718, 17, 1_300),
    a_talk(17, 3, 5, 18, 4_000),
    a_talk(18, 3, 6, 19, 3_500),
    a_em(19, 3, EMOTE_ONESHOT_YES, 28, 2_800),
    a_path(28, 3, PATH_BLOODFANG_NEAR_YORICK, 20, 3_000),
    a_em(20, 3, EMOTE_ONESHOT_ROAR, 21, 200),
    a_talk(21, 3, 7, 29, 2_300),
    a_path(30, 3, PATH_BLOODFANG_WITH_YORICK, 22, 3_000),
    a_ftalk(22, 3, 3.054326, 8, 23, 3_600),
    a_talk(23, 1, 2, 24, 4_850),
    a_face(31, 3, 0.0, 25, 1_100),
    a_talk(25, 3, 10, 26, 4_100),
    a_em(26, 3, EMOTE_ONESHOT_TALK, 38, 3_250),
    a_path(
        32,
        2,
        PATH_CROWLEY_EXIT,
        EVENT_FINISH_SCENE_EXSANGUINATE,
        4_000,
    ),
];

fn armoire_run_table_step(
    me: ObjectGuid,
    a: &mut Vec<Act>,
    g: [ObjectGuid; 4],
    sum: ObjectGuid,
    ArmoireStep(_, kind, next_ev, next_ms): ArmoireStep,
) {
    match kind {
        ArmoireKind::Camera(spell) => {
            p_cast(a, sum, sum, spell, true);
            sched(me, next_ev, next_ms);
        }
        ArmoireKind::Talk(actor, text_id, face) if !g[actor].is_empty() => {
            if let Some(o) = face {
                p_set_facing(a, g[actor], o);
            }
            p_talk(a, g[actor], text_id, Some(sum));
            sched(me, next_ev, next_ms);
        }
        ArmoireKind::Emote(actor, emote_id) if !g[actor].is_empty() => {
            p_emote(a, g[actor], emote_id);
            sched(me, next_ev, next_ms);
        }
        ArmoireKind::Face(actor, orient) if !g[actor].is_empty() => {
            p_set_facing(a, g[actor], orient);
            sched(me, next_ev, next_ms);
        }
        ArmoireKind::Path(actor, path) if !g[actor].is_empty() => {
            p_wp(a, g[actor], path);
            sched(me, next_ev, next_ms);
        }
        _ => {}
    }
}

fn armoire_run_special(
    me: ObjectGuid,
    a: &mut Vec<Act>,
    g: [ObjectGuid; 4],
    sum: ObjectGuid,
    ev: u32,
) {
    let [_, yorick, crowley, bloodfang] = g;
    match ev {
        EVENT_START_SCENE_EXSANGUINATE => {
            p_cast(a, sum, sum, SPELL_SUMMON_CROWLEY_BLOODFANG_MASTER, true);
            sched(me, 2, 100);
        }
        2 if !crowley.is_empty() => {
            p_wp(a, crowley, PATH_CROWLEY_ENTER);
            if !bloodfang.is_empty() {
                p_wp(a, bloodfang, PATH_BLOODFANG_ENTER);
                sched(me, 3, 7_000);
            }
        }
        3 if !crowley.is_empty() && !bloodfang.is_empty() => {
            p_face_obj(a, crowley, bloodfang);
            p_face_obj(a, bloodfang, crowley);
            sched(me, 4, 2_000);
        }
        29 if !bloodfang.is_empty() && !yorick.is_empty() => {
            p_rm_aura(a, yorick, SPELL_STEALTH);
            p_uflags(a, yorick, UnitFlags::UNINTERACTIBLE, false);
            p_cast(
                a,
                bloodfang,
                yorick,
                SPELL_RIDE_REVERSE_CAST_EXSANGUINATE,
                true,
            );
            sched(me, 30, 1_100);
        }
        24 if !bloodfang.is_empty() && !yorick.is_empty() => {
            p_cast(a, bloodfang, yorick, SPELL_EJECT_PASSENGER_01, false);
            a.push(Act::DoAction {
                target: yorick,
                action_id: ACTION_RANE_JUMP_DEATH,
            });
            p_talk(a, bloodfang, 9, Some(sum));
            sched(me, 31, 3_600);
        }
        38 => {
            p_cast(a, sum, sum, SPELL_ARMOIRE_CAMERA_ON_CROWLEY, true);
            if !bloodfang.is_empty() {
                p_walk(a, bloodfang, false);
                p_wp(a, bloodfang, PATH_BLOODFANG_EXIT);
                sched(me, 32, 3_000);
            }
        }
        EVENT_FINISH_SCENE_EXSANGUINATE => {
            if !crowley.is_empty() {
                p_cast(a, crowley, sum, SPELL_KILL_CREDIT_YORICK, false);
            }
            if !yorick.is_empty() {
                p_cast(a, yorick, sum, SPELL_CANCEL_SUMMON_YORICK, true);
            }
            p_note(a, "clear_movement", format!("target={sum}"));
            p_rm_aura(a, sum, SPELL_HIDDEN_IN_ARMOIRE);
            p_note(a, "exit_vehicle", format!("target={sum}"));
        }
        _ => {}
    }
}

/// C++ `npc_silverpine_armoire` (`zone_silverpine_forest.cpp:1907-2514`).
fn armoire_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.clear_events()),
        CH::IsSummonedBy => {
            if let Some(sg) = ctx.actor.as_ref().map(|a| a.guid) {
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::PassengerBoarded if ctx.apply => {
            if let Some((pg, true)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|p| (p.guid, p.has_active_quest(QUEST_WAITING_TO_EXSANGUINATE)))
            {
                with_state(me, |st| {
                    if st.guid_slots[0].is_empty() {
                        st.guid_slots[0] = pg;
                    }
                    st.schedule_event(EVENT_START_SCENE_EXSANGUINATE, 400);
                });
            }
        }
        CH::PassengerBoarded => {
            let [_, yorick, crowley, bloodfang] = with_state(me, |st| st.guid_slots);
            let a = &mut ctx.actions;
            if !crowley.is_empty() {
                p_despawn(a, crowley, 0);
            }
            if !bloodfang.is_empty() {
                p_despawn(a, bloodfang, 0);
            }
            if !yorick.is_empty() {
                p_cast(a, yorick, yorick, SPELL_CANCEL_SUMMON_YORICK, true);
            }
            a.push(Act::DespawnSelf { delay_ms: 1_000 });
        }
        CH::SetGuidData => {
            let slot = match ctx.data_id {
                NPC_DEATHSTALKER_RANE_YORICK => Some(1),
                NPC_LORD_DARIUS_CROWLEY => Some(2),
                NPC_PACKLEADER_IVAR_BLOODFANG => Some(3),
                _ => None,
            };
            if let Some(i) = slot {
                with_state(me, |st| st.guid_slots[i] = ctx.data_guid);
            }
        }
        CH::UpdateAi => {
            let (saved, g) = with_state(me, |st| (st.guid_slots[0], st.guid_slots));
            let Some(sum) = ctx
                .creature
                .owner_guid
                .filter(|o| !o.is_empty())
                .or_else(|| (!saved.is_empty()).then_some(saved))
            else {
                return;
            };
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            let a = &mut ctx.actions;
            for ev in due {
                if let Some(&step) = ARMOIRE_STEPS.iter().find(|s| s.0 == ev) {
                    armoire_run_table_step(me, a, g, sum, step);
                } else {
                    armoire_run_special(me, a, g, sum, ev);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `at_silverpine_forsaken_rear_guard` (`zone_silverpine_forest.cpp:2786-2816`).
fn at_forsaken_rear_guard(ctx: &mut AreaTriggerScriptCtxLikeCpp, hook: AtH) {
    if hook != AtH::OnTrigger || !ctx.entered {
        ctx.handled = false;
        return;
    }
    ctx.handled = true;
    let Some((p_pos, r_lost, r_deeper, r_poison)) = ctx
        .unit
        .as_ref()
        .filter(|u| u.is_player && u.is_alive)
        .map(|p| {
            (
                p.position,
                p.has_rewarded_quest(QUEST_LOST_IN_THE_DARKNESS),
                p.has_rewarded_quest(QUEST_DEEPER_INTO_DARKNESS),
                p.has_rewarded_quest(QUEST_ITS_ONLY_POISONOUS),
            )
        })
    else {
        return;
    };
    let (want_entry, action_id) = if !r_lost && !r_deeper {
        (NPC_ADMIRAL_HATCHET, ACTION_HATCHET_START_CONVERSATION)
    } else if !r_poison {
        (NPC_APOTHECARY_WORMCRUD, ACTION_WORMCRUD_START_CONVERSATION)
    } else {
        return;
    };
    let nearest = ctx
        .inside_units
        .iter()
        .chain(ctx.caster.iter())
        .filter(|u| u.is_creature && u.is_alive && u.entry == want_entry)
        .filter_map(|u| {
            let d = dist_3d(p_pos, u.position);
            (d <= 50.0).then_some((u.guid, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g);
    if let Some(target) = nearest {
        ctx.push_action(Act::DoAction { target, action_id });
    }
}

fn rocka_cache_gorgar(ctx: &Ctx) {
    if let Some(gg) = near_actor(ctx, 50.0, |a| {
        a.is_creature && a.is_alive && a.entry == NPC_SALTY_GORGAR
    })
    .map(|a| a.guid)
    {
        with_state(ctx.creature.guid, |st| {
            if st.guid_slots[0].is_empty() {
                st.guid_slots[0] = gg;
            }
        });
    }
}

fn rocka_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, gorgar) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_ROCKA_CHECK_CONVERSATION => {
                let on_cd = with_state(me, |st| {
                    let cd = st.has_flag(0);
                    if !cd {
                        st.set_flag(0, true);
                        st.schedule_event(EVENT_ROCKA_CHOOSE_CONVERSATION, 250);
                        st.schedule_event(EVENT_ROCKA_CONVERSATION_COOLDOWN, 180_000);
                    }
                    cd
                });
                if on_cd {
                    return;
                }
            }
            EVENT_ROCKA_CHOOSE_CONVERSATION => {
                sched(me, EVENT_ROCKA_TALK + rng_range(0, 4) * 10, 750);
            }
            // Mirrors C++ `zone_silverpine_forest.cpp:2647-2745` verbatim
            // (including `+40 -> +1` and `+41 -> +2` schedule targets).
            10 | 20 | 30 | 40 => {
                p_talk(a, me, ((ev - 10) / 5) as u8, None);
                sched(me, ev + 1, 20_000);
            }
            11 | 21 | 31 | 41 => {
                if !gorgar.is_empty() {
                    p_talk(a, gorgar, ((ev - 11) / 10) as u8, None);
                }
                sched(me, ev + 1, 20_000);
            }
            12 | 22 | 32 | 42 => p_talk(a, me, (((ev - 12) / 5) + 1) as u8, None),
            50 => {
                p_talk(a, me, 8, None);
                sched(me, EVENT_ROCKA_TALK + 1, 20_000);
            }
            51 => {
                if !gorgar.is_empty() {
                    p_talk(a, gorgar, 4, None);
                }
                sched(me, EVENT_ROCKA_TALK + 2, 20_000);
            }
            52 => p_talk(a, me, 9, None),
            EVENT_ROCKA_CONVERSATION_COOLDOWN => with_state(me, |st| {
                st.set_flag(0, false);
                st.clear_events();
            }),
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_salty_rocka` (`zone_silverpine_forest.cpp:2606-2770`).
fn salty_rocka_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => rocka_cache_gorgar(ctx),
        CH::Reset => with_state(me, |st| {
            st.set_flag(0, false);
            st.clear_events();
        }),
        CH::SetGuidData
            if ctx.data_id == NPC_SALTY_GORGAR || ctx.data_guid.entry() == NPC_SALTY_GORGAR =>
        {
            with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
        }
        CH::MoveInLineOfSight => {
            rocka_cache_gorgar(ctx);
            let near_player = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .is_some_and(|p| dist_2d(p.position, ctx.creature.position) < 20.0);
            if near_player {
                sched(me, EVENT_ROCKA_CHECK_CONVERSATION, 250);
            }
        }
        CH::UpdateAi => rocka_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn wormcrud_record_sea_orc(me: ObjectGuid, orc_guid: ObjectGuid) {
    if orc_guid.is_empty() {
        return;
    }
    with_state(me, |st| {
        let _ = st.track_guid_once(orc_guid);
        if st.tracked_guids.len() >= 3 {
            st.guid_slots[..3].copy_from_slice(&st.tracked_guids[..3]);
        }
    });
}

/// C++ `npc_silverpine_apothecary_wormcrud`
/// (`zone_silverpine_forest.cpp:2834-2935`).
fn apothecary_wormcrud_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::MoveInLineOfSight => {
            if let Some(og) = near_actor(ctx, 5.0, |a| {
                a.is_creature && a.is_alive && a.entry == NPC_DRUNKEN_ORC_SEA_DOG
            })
            .map(|a| a.guid)
            {
                wormcrud_record_sea_orc(me, og);
            }
        }
        CH::SetGuidData
            if ctx.data_id == NPC_DRUNKEN_ORC_SEA_DOG
                || ctx.data_guid.entry() == NPC_DRUNKEN_ORC_SEA_DOG =>
        {
            wormcrud_record_sea_orc(me, ctx.data_guid);
        }
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.set_flag(0, false);
        }),
        CH::DoAction if ctx.action_id == ACTION_WORMCRUD_START_CONVERSATION => {
            with_state(me, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(EVENT_WORMCRUD_TALK, 15_000);
                    st.schedule_event(EVENT_WORMCRUD_CONVERSATION_COOLDOWN, 215_000);
                }
            });
        }
        CH::UpdateAi => {
            let (due, orcs) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots));
            let a = &mut ctx.actions;
            for ev in due {
                match ev {
                    4..=6 => {
                        let idx = (ev - EVENT_WORMCRUD_TALK) as usize;
                        if !orcs[idx].is_empty() {
                            p_talk(a, orcs[idx], idx as u8, None);
                        }
                        sched(me, ev + 1, 12_000);
                    }
                    7 => p_talk(a, me, 0, None),
                    EVENT_WORMCRUD_CONVERSATION_COOLDOWN => with_state(me, |st| {
                        st.clear_events();
                        st.set_flag(0, false);
                    }),
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn hatchet_cache_torok(ctx: &Ctx) {
    if let Some(tg) = near_actor(ctx, 30.0, |a| {
        a.is_creature && a.is_alive && a.entry == NPC_WARLORD_TOROK
    })
    .map(|a| a.guid)
    {
        with_state(ctx.creature.guid, |st| {
            if st.guid_slots[0].is_empty() {
                st.guid_slots[0] = tg;
            }
        });
    }
}

fn hatchet_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, torok) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            3 => {
                p_talk(a, me, 0, None);
                sched(me, 4, 8_000);
            }
            4 => {
                if !torok.is_empty() {
                    p_talk(a, torok, 0, None);
                }
                sched(me, 5, 6_000);
            }
            5 => {
                p_talk(a, me, 1, None);
                sched(me, 6, 6_000);
            }
            6 if !torok.is_empty() => {
                p_anim_kit(a, torok, ANIMKIT_TOROK);
                p_talk(a, torok, 1, None);
            }
            EVENT_HATCHET_CONVERSATION_COOLDOWN => with_state(me, |st| {
                st.clear_events();
                st.set_flag(0, false);
            }),
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_admiral_hatchet` (`zone_silverpine_forest.cpp:2961-3077`).
fn admiral_hatchet_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::MoveInLineOfSight => hatchet_cache_torok(ctx),
        CH::SetGuidData
            if ctx.data_id == NPC_WARLORD_TOROK || ctx.data_guid.entry() == NPC_WARLORD_TOROK =>
        {
            with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
        }
        CH::QuestAccept if ctx.quest_id == QUEST_STEEL_THUNDER => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| p.guid) {
                p_cast(&mut ctx.actions, pg, pg, SPELL_SUMMON_ORC_SEA_PUP, false);
            }
        }
        CH::QuestReward => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| p.guid) {
                if ctx.quest_id == QUEST_STEEL_THUNDER {
                    p_cast(&mut ctx.actions, pg, pg, SPELL_SEA_PUP_TRIGGER, true);
                } else if ctx.quest_id == QUEST_LOST_IN_THE_DARKNESS {
                    p_cast(
                        &mut ctx.actions,
                        pg,
                        pg,
                        SPELL_DESPAWN_ALL_SUMMONS_LOST_IN_DARKNESS,
                        true,
                    );
                }
            }
        }
        CH::GossipSelect => {
            ctx.handled = false;
            if let Some((pg, has_q)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|p| (p.guid, p.has_active_quest(QUEST_STEEL_THUNDER)))
            {
                let a = &mut ctx.actions;
                if has_q {
                    p_cast(a, pg, pg, SPELL_SUMMON_ORC_SEA_PUP, false);
                }
                a.push(Act::CloseGossipMenu { player: pg });
            }
        }
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.set_flag(0, false);
        }),
        CH::DoAction if ctx.action_id == ACTION_HATCHET_START_CONVERSATION => {
            with_state(me, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(EVENT_HATCHET_TALK, 1_000);
                    st.schedule_event(EVENT_HATCHET_CONVERSATION_COOLDOWN, 230_000);
                }
            });
        }
        CH::UpdateAi => hatchet_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Armoire, Forsaken Rear Guard AT, Rocka, Wormcrud, and Hatchet.
pub(super) fn register_silverpine_a4(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipSelect as Gs, IsSummonedBy as Is,
        JustAppeared as Ja, MoveInLineOfSight as Los, PassengerBoarded as Pb, QuestAccept as Qa,
        QuestReward as Qr, Reset as Rs, SetGuidData as Sg, UpdateAi as Ua,
    };
    reg.register_creature_script(
        "npc_silverpine_armoire",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Is, Pb, Sg, Ua, Cr], armoire_ai),
    );
    reg.register_areatrigger_script(
        "at_silverpine_forsaken_rear_guard",
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], at_forsaken_rear_guard),
    );
    reg.register_creature_script(
        "npc_silverpine_salty_rocka",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Sg, Los, Ua, Cr], salty_rocka_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_apothecary_wormcrud",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Los, Sg, Rs, Da, Ua, Cr], apothecary_wormcrud_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_admiral_hatchet",
        CreatureScriptHandlerLikeCpp::new(
            &[Ja, Los, Sg, Qa, Qr, Gs, Rs, Da, Ua, Cr],
            admiral_hatchet_ai,
        ),
    );
}
