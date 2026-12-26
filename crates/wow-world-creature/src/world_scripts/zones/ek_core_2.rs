// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Eastern Kingdoms core (`p254-ek-core`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 (part 2 of 3): Duskwood AT (`1`), Elwynn Forest (`6`),
//! Eversong Woods (`2`), and The Hinterlands (`1`).

use wow_constants::unit::NPCFlags1;
use wow_core::{ObjectGuid, Position};
use wow_world_core::session::ConversationScriptEventKindLikeCpp as ConvKind;

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp,
    AreaTriggerScriptHandlerLikeCpp, ConversationWorldScriptCtxLikeCpp,
    ConversationWorldScriptHandlerLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx,
};

use super::ek_core_1::{
    EFFECT_MOTION_TYPE, NPC_TWILIGHT_CORRUPTER, POINT_ID_FACING, POINT_MOTION_TYPE, SUM_MANUAL,
    find_tracked, near_actor, p_cast, p_despawn, p_emote, p_move, p_note, p_npc_flags, p_smooth,
    p_sound, p_summon, p_talk, p_walk, p_wp, pos_facing, pos4, reg_creatures, sched,
    upsert_tracked,
};

const QUEST_NIGHTMARES_CORRUPTION: u32 = 8_735;

const STORMWIND_PATH: u32 = 644_000;
const GOLDSHIRE_PATH: u32 = 644_008;
const WOODS_PATH: u32 = 644_016;
const HOUSE_PATH: u32 = 644_024;
const LISA_PATH: u32 = 645_600;
const CAMERON_SOUNDS: [u32; 6] = [1_171, 1_172, 8_585, 8_580, 6_916, 3_416];
const CAMERON_CHILDREN: [u32; 5] = [804, 806, 807, 810, 811];
const NPC_LISA: u32 = 807;
const GAME_EVENT_COG: u32 = 76;

#[allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::approx_constant
)]
const CAMERON_HOUSE_COORDS: &[f32] = &[
    -9373.521, -67.71767, 69.201965, 1.117011, -9374.94, -62.51654, 69.201965, 5.201081, -9371.013,
    -71.20811, 69.201965, 1.937315, -9368.419, -66.47543, 69.201965, 3.141593, -9372.376,
    -65.49946, 69.201965, 4.206244, -9377.477, -67.8297, 69.201965, 0.296706,
];

const QUEST_INFORMANT: u32 = 72_405;
const QUEST_ROTTEN_MEMORIES: u32 = 72_409;
const QUEST_CLASSINGTON: u32 = 72_426;
const GOSSIP_MENU_BASEMENT: u32 = 30_224;
const SPELL_ONYXIA_SCENE: u32 = 402_962;
const CONVO_INFORMANT_HELLO: u32 = 20_340;
const CONVO_INFORMANT: u32 = 20_342;
const CONVO_ROTTEN_MEMORIES: u32 = 20_345;
const CONVO_CLASSINGTON: u32 = 20_387;
const LINE_VANESSA_TP: u32 = 53_702;
const LINE_VANESSA_MOVE: u32 = 52_465;
const LINE_MATHIAS_CREDIT: u32 = 52_466;
const LINE_VANESSA_WALK: u32 = 52_595;
const LINE_CLONE_FACING: u32 = 52_593;
const NPC_MATHIAS_SHAW: u32 = 198_896;
const NPC_VANESSA_VANCLEEF: u32 = 198_883;
const PATH_VANESSA_BASEMENT: u32 = 15_910_640;
const SPELL_VANESSA_STEALTH: u32 = 228_928;
const SPELL_VANESSA_TP: u32 = 396_357;
const SPELL_VANESSA_CS: u32 = 396_359;
const SPELL_VANESSA_VANISH: u32 = 210_194;
const SPELL_VANESSA_DESPAWN: u32 = 186_810;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const VANESSA_CLONE_C: [f32; 4] = [-9462.44, -11.7101, 50.161, 2.99500];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const VANESSA_STATIC_C: [f32; 4] = [-9468.16, -3.6128, 49.876, 4.47226];

const PATH_FIRST_PATH: u32 = 4_755_520;
const PATH_LAST_PATH: u32 = 4_755_552;
const GO_FIREWORKS_LAUNCHER: u32 = 180_771;
const SPELL_SMALL_YELLOW_ROCKET: u32 = 26_295;
const NPC_SHARPBEAK_CAMP: u32 = 43_161;
const NPC_SHARPBEAK_JINTHAALOR: u32 = 51_125;
const SPELL_EJECT_ALL_PASSENGERS: u32 = 50_630;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const SHARPBEAK_CAMP_PATH: &[f32] = &[
    -75.40077, -4037.111, 114.6418, -68.80193, -4034.235, 123.6844, -62.2031, -4031.36, 132.727,
    -48.5851, -4008.04, 156.977, -26.2691, -3987.88, 176.755, 11.5087, -3960.86, 203.561, 45.0087,
    -3922.58, 236.672, 75.4427, -3856.91, 255.672, 74.8351, -3768.84, 279.839, -53.0104, -3582.62,
    287.755, -169.123, -3582.08, 282.866, -241.8403, -3625.01, 247.4203,
];

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const SHARPBEAK_JINTHAALOR_PATH: &[f32] = &[
    -249.4681, -3632.487, 232.6947, -241.606, -3627.713, 236.6187, -235.6163, -3624.076, 239.6081,
    -226.8698, -3623.929, 244.8882, -193.6406, -3618.776, 244.8882, -149.7292, -3613.349, 244.8882,
    -103.8976, -3623.828, 238.0368, -41.33681, -3710.568, 232.4109, 6.201389, -3739.243, 214.2869,
    37.44097, -3773.431, 189.465, 44.21875, -3884.991, 177.7446, 39.81424, -3934.679, 168.1627,
    32.17535, -3983.781, 166.1228, 21.34896, -4005.293, 162.9598, -5.734375, -4028.695, 149.0161,
    -23.23611, -4040.689, 140.1189, -35.45139, -4047.543, 133.2071, -59.21181, -4051.257, 128.0297,
    -76.90625, -4040.207, 126.0433, -77.51563, -4022.026, 123.2135,
];

fn path_id(ctx: &Ctx) -> u32 {
    if ctx.data_id != 0 {
        ctx.data_id
    } else {
        ctx.movement_type
    }
}

fn cameron_move_children(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let mut ord = [0usize, 1, 2, 3, 4, 5];
    for i in (1..6).rev() {
        ord.swap(i, rng_range(0, i as u32) as usize);
    }
    let at = |idx: usize| {
        let b = ord[idx] * 4;
        let c = CAMERON_HOUSE_COORDS;
        Position::new(c[b], c[b + 1], c[b + 2], c[b + 3])
    };
    let children = with_state(me, |st| st.tracked_guids.clone());
    let a = &mut ctx.actions;
    for (slot, &child) in children.iter().take(5).enumerate() {
        p_note(a, "formation_remove", format!("member={child}"));
        p_walk(a, child, true);
        p_move(a, child, 0, at(slot));
    }
    p_walk(a, me, true);
    p_move(a, me, 0, at(5));
}

fn cameron_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        st.has_flag(0).then(|| {
            (
                st.update_events(ctx.diff_ms),
                find_tracked(st, NPC_LISA),
                st.tracked_guids.len(),
            )
        })
    });
    let Some((due, lisa, count)) = step else {
        return;
    };
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            1 => p_wp(a, me, GOLDSHIRE_PATH),
            2 => p_wp(a, me, WOODS_PATH),
            3 => p_wp(a, me, HOUSE_PATH),
            4 => {
                if let Some(l) = lisa {
                    p_wp(a, l, LISA_PATH);
                }
            }
            5 => p_sound(a, me, CAMERON_SOUNDS[rng_range(0, 5) as usize]),
            6 => {
                if count > 0 {
                    p_note(
                        a,
                        "formation_reform",
                        format!("leader={me} members={count}"),
                    );
                }
                p_wp(a, me, STORMWIND_PATH);
            }
            _ => {}
        }
    }
}

/// C++ `npc_cameron` (`zone_elwynn_forest.cpp:88-283`).
fn cameron_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    let toggle = |on: bool| {
        with_state(me, |st| {
            st.set_flag(0, on);
            if on {
                st.schedule_event(6, 2_000);
            } else {
                st.clear_events();
            }
        });
    };
    match hook {
        CH::Reset => toggle(false),
        CH::SetData if ctx.data_id == GAME_EVENT_COG => toggle(ctx.data_value != 0),
        CH::DoAction if ctx.action_id == GAME_EVENT_COG as i32 => toggle(true),
        CH::DoAction if ctx.action_id == -(GAME_EVENT_COG as i32) => toggle(false),
        CH::MoveInLineOfSight => {
            if let Some(a) = near_actor(ctx, 25.0, |a| {
                a.is_creature && CAMERON_CHILDREN.contains(&a.entry)
            }) {
                with_state(me, |st| upsert_tracked(st, a.guid));
            }
        }
        CH::SetGuidData if CAMERON_CHILDREN.contains(&ctx.data_guid.entry()) => {
            with_state(me, |st| upsert_tracked(st, ctx.data_guid));
        }
        CH::WaypointReached => {
            let key = (path_id(ctx), ctx.movement_point_id);
            let a = &mut ctx.actions;
            match key {
                (STORMWIND_PATH, 57) => {
                    p_note(a, "move_random", format!("target={me} dist=10.0"));
                    sched(me, 1, 660_000);
                }
                (GOLDSHIRE_PATH, 32) => {
                    p_note(a, "move_random", format!("target={me} dist=10.0"));
                    sched(me, 2, 900_000);
                }
                (WOODS_PATH, 22) => {
                    p_note(a, "move_random", format!("target={me} dist=10.0"));
                    with_state(me, |st| {
                        st.schedule_event(3, 360_000);
                        st.schedule_event(4, 2_000);
                    });
                }
                (HOUSE_PATH, 35) => {
                    cameron_move_children(ctx);
                    sched(me, 5, 30_000);
                }
                _ => {}
            }
        }
        CH::UpdateAi => cameron_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_master_mathias_shaw_human_heritage_lions_pride_inn_basement`
/// (`zone_elwynn_forest.cpp:369-401`).
fn mathias_ai(ctx: &mut Ctx, hook: CH) {
    match hook {
        CH::QuestAccept if ctx.quest_id == QUEST_CLASSINGTON => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let (player, a) = (p.guid, &mut ctx.actions);
                p_note(a, "phasing_condition_change", format!("player={player}"));
                a.push(Act::StartConversation {
                    player,
                    conversation_entry: CONVO_CLASSINGTON,
                });
            }
        }
        CH::GossipSelect => {
            ctx.handled = true;
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let (player, a) = (p.guid, &mut ctx.actions);
            if ctx.menu_id == GOSSIP_MENU_BASEMENT && ctx.gossip_list_id == 2 {
                a.push(Act::CloseGossipMenu { player });
                p_cast(a, player, player, SPELL_ONYXIA_SCENE, true);
            } else if ctx.menu_id == GOSSIP_MENU_BASEMENT && ctx.gossip_list_id == 0 {
                a.push(Act::CloseGossipMenu { player });
                a.push(Act::StartConversation {
                    player,
                    conversation_entry: CONVO_INFORMANT,
                });
            }
        }
        _ => {}
    }
}

/// C++ `npc_vanessa_vancleef_human_heritage_lions_pride_inn_basement`
/// (`zone_elwynn_forest.cpp:404-455`).
fn vanessa_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::QuestAccept if ctx.quest_id == QUEST_ROTTEN_MEMORIES => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                ctx.push_action(Act::StartConversation {
                    player: p.guid,
                    conversation_entry: CONVO_ROTTEN_MEMORIES,
                });
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == 1 =>
        {
            sched(me, 3, 1_000);
        }
        CH::WaypointReached if path_id(ctx) == PATH_VANESSA_BASEMENT => sched(me, 2, 0),
        CH::UpdateAi => {
            let (p, a) = (ctx.creature.position, &mut ctx.actions);
            for ev in with_state(me, |st| st.update_events(ctx.diff_ms)) {
                if ev == 3 {
                    p_note(a, "set_virtual_item", format!("target={me} slot=1 item=0"));
                    p_npc_flags(a, me, (NPCFlags1::GOSSIP | NPCFlags1::QUEST_GIVER).bits());
                    p_move(
                        a,
                        me,
                        POINT_ID_FACING,
                        Position::new(p.x, p.y, p.z, VANESSA_STATIC_C[3]),
                    );
                    p_emote(a, me, 743);
                } else if ev == 2 {
                    p_cast(a, me, me, SPELL_VANESSA_VANISH, true);
                    p_cast(a, me, me, SPELL_VANESSA_DESPAWN, true);
                    a.push(Act::DespawnSelf { delay_ms: 1_000 });
                }
            }
        }
        CH::Reset => with_state(me, |st| st.clear_events()),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `at_human_heritage_lions_pride_inn_basement_enter` (`zone_elwynn_forest.cpp:457-469`).
fn at_basement_enter(ctx: &mut AreaTriggerScriptCtxLikeCpp, hook: AtH) {
    if hook == AtH::OnUnitEnter
        && let Some(p) = ctx
            .unit
            .as_ref()
            .filter(|u| u.is_player && u.has_active_quest(QUEST_INFORMANT))
    {
        ctx.push_action(Act::StartConversation {
            player: p.guid,
            conversation_entry: CONVO_INFORMANT_HELLO,
        });
    }
}

fn init_basement_clones(ctx: &mut ConversationWorldScriptCtxLikeCpp, cid: u32, van_pos: Position) {
    let Some(creator) = ctx.event.actor_guid.filter(|g| !g.is_empty()) else {
        return;
    };
    let cg = ctx.event.conversation_guid;
    let (r, m, b) = (
        creator.realm_id(),
        ctx.event.map_id,
        cg.counter().saturating_mul(2),
    );
    let mathias = ObjectGuid::create_creature_like_cpp(r, m, NPC_MATHIAS_SHAW, b + 1);
    let vanessa = ObjectGuid::create_creature_like_cpp(r, m, NPC_VANESSA_VANCLEEF, b + 2);
    with_state(cg, |st| {
        st.reset();
        (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2]) = (creator, mathias, vanessa);
    });
    let a = &mut ctx.actions;
    p_summon(a, creator, NPC_MATHIAS_SHAW, Position::ZERO, 0, SUM_MANUAL);
    p_summon(a, creator, NPC_VANESSA_VANCLEEF, van_pos, 0, SUM_MANUAL);
    p_npc_flags(a, mathias, 0);
    p_npc_flags(a, vanessa, 0);
    p_note(
        a,
        "conversation_add_actors",
        format!("convo={cid} mathias={mathias} vanessa={vanessa} vanessa_virtual_item_slot1=copy0"),
    );
}

/// C++ `conversation_an_unlikely_informant` (`zone_elwynn_forest.cpp:472-582`).
fn convo_informant(ctx: &mut ConversationWorldScriptCtxLikeCpp) {
    let cg = ctx.event.conversation_guid;
    match ctx.event.kind {
        ConvKind::Create => init_basement_clones(ctx, CONVO_INFORMANT, pos4(VANESSA_CLONE_C)),
        ConvKind::Start => {
            with_state(cg, |st| st.set_flag(0, true));
            p_note(
                &mut ctx.actions,
                "conversation_schedule_lines",
                format!("convo={CONVO_INFORMANT} lines=53702,52465,52466"),
            );
        }
        ConvKind::LineStarted => {
            let Some(line) = ctx.event.line_id else {
                return;
            };
            let (o, m, v) = with_state(cg, |st| {
                (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2])
            });
            if m.is_empty() || v.is_empty() {
                return;
            }
            let a = &mut ctx.actions;
            match line {
                LINE_VANESSA_TP if !o.is_empty() => {
                    p_cast(a, v, o, SPELL_VANESSA_TP, true);
                    p_cast(a, v, o, SPELL_VANESSA_CS, true);
                    a.push(Act::remove_aura(v, SPELL_VANESSA_STEALTH, None));
                    p_emote(a, v, 333);
                }
                LINE_VANESSA_MOVE => {
                    p_walk(a, v, true);
                    p_emote(a, v, 30);
                    p_move(a, v, 1, pos4(VANESSA_STATIC_C));
                }
                LINE_MATHIAS_CREDIT if !o.is_empty() => {
                    a.push(Act::KillCredit {
                        player: o,
                        creature_entry: NPC_MATHIAS_SHAW,
                    });
                    p_despawn(a, v, 0);
                    p_npc_flags(a, m, (NPCFlags1::GOSSIP | NPCFlags1::QUEST_GIVER).bits());
                }
                0 => {
                    p_despawn(a, m, 0);
                    let _ = cleanup_state(cg);
                }
                _ => {}
            }
        }
    }
}

/// C++ `conversation_the_new_classington_estate` (`zone_elwynn_forest.cpp:585-690`).
fn convo_classington(ctx: &mut ConversationWorldScriptCtxLikeCpp) {
    let cg = ctx.event.conversation_guid;
    match ctx.event.kind {
        ConvKind::Create => init_basement_clones(ctx, CONVO_CLASSINGTON, pos4(VANESSA_STATIC_C)),
        ConvKind::Start => {
            with_state(cg, |st| st.set_flag(0, true));
            p_note(
                &mut ctx.actions,
                "conversation_schedule_lines",
                format!("convo={CONVO_CLASSINGTON} lines=52595,52593"),
            );
        }
        ConvKind::LineStarted => {
            let Some(line) = ctx.event.line_id else {
                return;
            };
            let (m, v, done) = with_state(cg, |st| {
                let d = st.has_flag(1);
                if line == LINE_CLONE_FACING && !d {
                    st.set_flag(1, true);
                }
                (st.guid_slots[1], st.guid_slots[2], d)
            });
            if m.is_empty() || v.is_empty() {
                return;
            }
            let a = &mut ctx.actions;
            match line {
                LINE_CLONE_FACING if !done => {
                    p_emote(a, v, 11);
                    p_note(a, "set_facing_to_object", format!("unit={m} target={v}"));
                }
                LINE_CLONE_FACING => {
                    p_note(a, "set_facing_to_object", format!("unit={v} target={m}"));
                }
                LINE_VANESSA_WALK => {
                    p_note(a, "set_facing_home", format!("unit={m}"));
                    p_emote(a, v, 30);
                    p_wp(a, v, PATH_VANESSA_BASEMENT);
                }
                0 => {
                    p_despawn(a, m, 0);
                    let _ = cleanup_state(cg);
                }
                _ => {}
            }
        }
    }
}

fn run_partygoer_roll(ctx: &mut Ctx, roll: u32, pather: bool) {
    let (me, a) = (ctx.creature.guid, &mut ctx.actions);
    match roll {
        1..=3 => {
            p_emote(a, me, [1, 5, 11][(roll - 1) as usize]);
            sched(
                me,
                1,
                if pather {
                    11_000
                } else {
                    rng_range(13_000, 20_000)
                },
            );
        }
        4 => {
            let eq = rng_range(1, 2);
            p_note(
                a,
                "load_equipment",
                format!("target={me} id={eq} force=false"),
            );
            p_emote(a, me, 92);
            sched(me, if pather { 3 } else { 2 }, 4_000);
        }
        5 => {
            p_emote(a, me, 10);
            sched(
                me,
                if pather { 4 } else { 3 },
                if pather {
                    6_000
                } else {
                    rng_range(8_000, 16_000)
                },
            );
        }
        _ => {}
    }
}

/// C++ `npc_partygoer_pather` (`zone_eversong_woods.cpp:34-112`).
fn pather_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.u32_slots[0] = PATH_FIRST_PATH;
            st.schedule_event(2, rng_range(11_000, 14_000));
        }),
        CH::WaypointReached => with_state(me, |st| {
            let n = st.u32_slots[0].saturating_add(1);
            st.u32_slots[0] = if (PATH_FIRST_PATH..=PATH_LAST_PATH).contains(&n) {
                n
            } else {
                PATH_FIRST_PATH
            };
            st.schedule_event(2, rng_range(11_000, 14_000));
        }),
        CH::UpdateAi => {
            let (due, cur) = with_state(me, |st| {
                if st.u32_slots[0] == 0 {
                    st.u32_slots[0] = PATH_FIRST_PATH;
                }
                (st.update_events(ctx.diff_ms), st.u32_slots[0])
            });
            for ev in due {
                match ev {
                    1 => p_wp(&mut ctx.actions, me, cur),
                    2 => run_partygoer_roll(ctx, rng_range(1, 5), true),
                    3 => {
                        p_note(
                            &mut ctx.actions,
                            "load_equipment",
                            format!("target={me} id=0 force=true"),
                        );
                        sched(me, 1, 8_000);
                    }
                    4 => {
                        p_emote(&mut ctx.actions, me, 0);
                        sched(me, 1, 5_000);
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_partygoer` (`zone_eversong_woods.cpp:127-206`).
fn partygoer_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared | CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.f32_slots[0] = pos.orientation;
            st.schedule_event(1, rng_range(1_000, 20_000));
        }),
        CH::MoveInLineOfSight => {
            if let Some(a) = near_actor(ctx, 20.0, |a| a.entry == GO_FIREWORKS_LAUNCHER) {
                let p = a.position;
                with_state(me, |st| {
                    (st.f32_slots[1], st.f32_slots[2]) = (p.x, p.y);
                    st.set_flag(0, true);
                });
            }
        }
        CH::UpdateAi => {
            let (due, facing, cached) = with_state(me, |st| {
                let l = st
                    .has_flag(0)
                    .then(|| Position::xyz(st.f32_slots[1], st.f32_slots[2], pos.z));
                (st.update_events(ctx.diff_ms), st.f32_slots[0], l)
            });
            for ev in due {
                match ev {
                    1 => match rng_range(1, 6) {
                        r @ 1..=5 => run_partygoer_roll(ctx, r, false),
                        _ => {
                            let lp = near_actor(ctx, 20.0, |a| a.entry == GO_FIREWORKS_LAUNCHER)
                                .map(|a| a.position)
                                .or_else(|| cached.filter(|&p| dist_3d(pos, p) <= 20.0));
                            if let Some(p) = lp {
                                p_move(&mut ctx.actions, me, POINT_ID_FACING, pos_facing(pos, p));
                            }
                            sched(me, 4, 1_000);
                        }
                    },
                    2 => {
                        p_note(
                            &mut ctx.actions,
                            "load_equipment",
                            format!("target={me} id=0 force=true"),
                        );
                        sched(me, 1, rng_range(10_000, 20_000));
                    }
                    3 => {
                        p_emote(&mut ctx.actions, me, 0);
                        sched(me, 1, rng_range(10_000, 20_000));
                    }
                    4 => {
                        p_cast(&mut ctx.actions, me, me, SPELL_SMALL_YELLOW_ROCKET, false);
                        sched(me, 5, 3_000);
                    }
                    5 => {
                        p_move(
                            &mut ctx.actions,
                            me,
                            POINT_ID_FACING,
                            Position::new(pos.x, pos.y, pos.z, facing),
                        );
                        sched(me, 1, rng_range(12_000, 20_000));
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_sharpbeak` (`zone_hinterlands.cpp:86-137`).
fn sharpbeak_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.u32_slots[0] = 0),
        CH::PassengerBoarded if ctx.apply => {
            let (path, fly) = match ctx.creature.entry {
                NPC_SHARPBEAK_CAMP => (SHARPBEAK_CAMP_PATH, false),
                NPC_SHARPBEAK_JINTHAALOR => (SHARPBEAK_JINTHAALOR_PATH, true),
                _ => return,
            };
            with_state(me, |st| st.u32_slots[0] = (path.len() / 3) as u32);
            p_smooth(&mut ctx.actions, me, path, false, fly);
        }
        CH::MovementInform if ctx.movement_type == EFFECT_MOTION_TYPE => {
            let end_pt = with_state(me, |st| st.u32_slots[0]);
            if end_pt != 0 && ctx.movement_point_id == end_pt {
                p_cast(&mut ctx.actions, me, me, SPELL_EJECT_ALL_PASSENGERS, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `at_twilight_grove` (`zone_duskwood.cpp:142-156`).
#[allow(clippy::unreadable_literal)]
fn at_twilight_grove(ctx: &mut AreaTriggerScriptCtxLikeCpp, hook: AtH) {
    ctx.handled = false;
    if hook != AtH::OnTrigger || !ctx.entered {
        return;
    }
    let Some(p) = ctx
        .unit
        .as_ref()
        .filter(|u| u.is_player && u.has_active_quest(QUEST_NIGHTMARES_CORRUPTION))
    else {
        return;
    };
    if ctx.inside_units.iter().any(|u| {
        u.is_creature
            && u.is_alive
            && u.entry == NPC_TWILIGHT_CORRUPTER
            && dist_3d(p.position, u.position) <= 500.0
    }) {
        return;
    }
    let (pg, a) = (p.guid, &mut ctx.actions);
    let pos = Position::new(-10328.16, -489.57, 49.95, 0.0);
    p_summon(a, pg, NPC_TWILIGHT_CORRUPTER, pos, 60_000, SUM_MANUAL);
    let spk =
        ObjectGuid::create_creature_like_cpp(pg.realm_id(), ctx.map_id, NPC_TWILIGHT_CORRUPTER, 0);
    p_talk(a, spk, 0, Some(pg));
}

/// Register Duskwood AT (`1`), Elwynn Forest (`6`), Eversong Woods (`2`), and Hinterlands (`1`).
pub(super) fn register_elwynn_eversong_hinterlands(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipSelect as Gs, JustAppeared as Ja,
        MoveInLineOfSight as Los, MovementInform as Mi, PassengerBoarded as Pb, QuestAccept as Qa,
        Reset as Rs, SetData as Sd, SetGuidData as Sg, UpdateAi as Ua, WaypointReached as Wr,
    };
    reg_creatures(
        reg,
        &[
            (
                "npc_cameron",
                &[Rs, Sd, Da, Los, Sg, Wr, Ua, Cr],
                cameron_ai,
            ),
            (
                "npc_master_mathias_shaw_human_heritage_lions_pride_inn_basement",
                &[Qa, Gs],
                mathias_ai,
            ),
            (
                "npc_vanessa_vancleef_human_heritage_lions_pride_inn_basement",
                &[Qa, Mi, Wr, Ua, Rs, Cr],
                vanessa_ai,
            ),
            ("npc_partygoer_pather", &[Ja, Rs, Wr, Ua, Cr], pather_ai),
            ("npc_partygoer", &[Ja, Rs, Los, Ua, Cr], partygoer_ai),
            ("npc_sharpbeak", &[Rs, Pb, Mi, Cr], sharpbeak_ai),
        ],
    );
    reg.register_conversation_script(
        "conversation_an_unlikely_informant",
        ConversationWorldScriptHandlerLikeCpp::new(convo_informant),
    );
    reg.register_conversation_script(
        "conversation_the_new_classington_estate",
        ConversationWorldScriptHandlerLikeCpp::new(convo_classington),
    );
    reg.register_areatrigger_script(
        "at_twilight_grove",
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], at_twilight_grove),
    );
    reg.register_areatrigger_script(
        "at_human_heritage_lions_pride_inn_basement_enter",
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnUnitEnter], at_basement_enter),
    );
}
