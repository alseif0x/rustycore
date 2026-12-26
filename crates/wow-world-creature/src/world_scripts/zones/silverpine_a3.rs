// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest Shard A (`p255-silverpine-a`) non-spell `WorldScript`
//! ports from `TrinityCore` 3.4.3 `zone_silverpine_forest.cpp` (part 3 of 4):
//! Bat Handler Maggotbreath, Forsaken Bat, Abandoned Outhouse
//! (`GameObjectScript`), Deathstalker Rane Yorick, Lord Darius Crowley
//! (Exsanguinate), and Packleader Ivar Bloodfang (Exsanguinate).

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_2d_like_cpp as dist_2d,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    GameObjectScriptHandlerLikeCpp,
};

use super::silverpine_a1::{
    ACTION_RANE_JUMP_DEATH, GOSSIP_ACTION_INFO_DEF, GOSSIP_SENDER_MAIN, NPC_ARMOIRE_SUMMONED,
    NPC_DEATHSTALKER_RANE_YORICK, NPC_LORD_DARIUS_CROWLEY, NPC_PACKLEADER_IVAR_BLOODFANG,
    PATH_BLOODFANG_EXIT, PATH_CROWLEY_EXIT, POINT_ID_FACING, QUEST_WAITING_TO_EXSANGUINATE,
    REACT_PASSIVE, SPELL_HIDDEN_IN_ARMOIRE, SPELL_STEALTH, entry_or, find_tracked, near_actor,
    p_cast, p_energy_100, p_move, p_note, p_react, p_talk, p_uflags, p_wp, path_id, pos_facing,
    pos4, sched, upsert_tracked,
};

// ---- Bat Handler Maggotbreath (`zone_silverpine_forest.cpp:1336-1386`) ----
const QUEST_ITERATING_UPON_SUCCESS: u32 = 26_998;
const SPELL_SUMMON_FORSAKEN_BAT: u32 = 83_584;
const TALK_MAGGOTBREATH_ITERATING: u8 = 0;
const DATA_GOSSIP_MENU_MAGGOT: u32 = 11_892;

// ---- Forsaken Bat (`zone_silverpine_forest.cpp:1388-1590`) ----
const NPC_VILE_FIN_ORACLE: u32 = 1_908;
const NPC_BAT_HANDLER_MAGGOTBREATH: u32 = 44_825;
const SPELL_BLIGHT_CONCOCTION: u32 = 83_573;
const SPELL_GO_HOME: u32 = 83_594;
const EVENT_CHECK_FINISH_ITERATING: u32 = 1;
const ACTION_GO_HOME: i32 = 1;
const TALK_BAT_ARRIVED_TO_ISLE: u8 = 0;
const TALK_BAT_GOING_HOME: u8 = 1;
const PATH_BAT_TO_LAKE: u32 = 3_585_680;
const PATH_BAT_AROUND_LAKE: u32 = 3_585_688;
const PATH_BAT_TO_HOME: u32 = 3_585_696;
const WAYPOINT_LAST_POINT_TO_LAKE: u32 = 8;
const WAYPOINT_LAST_POINT_AROUND_LAKE: u32 = 32;
const WAYPOINT_LAST_POINT_TO_HOME: u32 = 7;
const DATA_ITERATING_QUEST_REQ: u32 = 50;

// ---- Abandoned Outhouse (`zone_silverpine_forest.cpp:1592-1616`) ----
const SPELL_SUMMON_DEATHSTALKER_YORICK: u32 = 83_751;

// ---- Deathstalker Rane Yorick (`zone_silverpine_forest.cpp:1618-1857`) ----
const SPELL_PERMANENT_FEIGN_DEATH: u32 = 29_266;
const EVENT_START_QUEST_EXSANGUINATE: u32 = 1;
const EVENT_WAIT_FOR_PLAYER_EXSANGUINATE: u32 = 3;
const EVENT_RANE_HIDE: u32 = 4;
const EVENT_SET_GUID_FOR_ARMOIRE: u32 = 5;
const EVENT_RANE_TALK_TO_PLAYER: u32 = 6;
const EVENT_RANE_LAST_MOVE: u32 = 7;
const EVENT_RANE_SKIPS_PATH: u32 = 9;
const ACTION_RANE_SKIP_PATH: i32 = 2;
const TALK_YORICK_EXSANGUINATE_SUMMON: u8 = 0;
const TALK_YORICK_EXSANGUINATE_HIDE: u8 = 1;
const PATH_YORICK_UP: u32 = 3_590_560;
const PATH_YORICK_HIDE: u32 = 3_590_568;
const WAYPOINT_CLOSE_TO_ARMOIRE: u32 = 15;
const WAYPOINT_HIDDEN_NEXT_TO_ARMOIRE: u32 = 2;
const WAYPOINT_ON_CROWLEY_DESPAWN: u32 = 2;
const WAYPOINT_ON_BLOODFANG_DESPAWN: u32 = 3;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const YORICK_READY_POS: [f32; 4] = [1313.7, 1211.99, 58.5, 4.564474];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const YORICK_DEATH_POS: [f32; 4] = [1295.52, 1206.58, 58.501, 0.0];

/// C++ `npc_silverpine_bat_handler_maggotbreath`
/// (`zone_silverpine_forest.cpp:1348-1386`).
fn maggotbreath_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::GossipHello => {
            ctx.handled = true;
            let Some((pg, has_q)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|p| (p.guid, p.has_active_quest(QUEST_ITERATING_UPON_SUCCESS)))
            else {
                return;
            };
            let text_id = if ctx.menu_id != 0 {
                ctx.menu_id
            } else {
                DATA_GOSSIP_MENU_MAGGOT
            };
            let a = &mut ctx.actions;
            if has_q {
                a.push(Act::AddGossipItem {
                    player: pg,
                    icon: 0,
                    text: format!("menu:{DATA_GOSSIP_MENU_MAGGOT}:0"),
                    sender: GOSSIP_SENDER_MAIN,
                    action: GOSSIP_ACTION_INFO_DEF,
                });
            }
            a.push(Act::AddGossipItem {
                player: pg,
                icon: 0,
                text: format!("menu:{DATA_GOSSIP_MENU_MAGGOT}:1"),
                sender: GOSSIP_SENDER_MAIN,
                action: GOSSIP_ACTION_INFO_DEF + 1,
            });
            a.push(Act::SendGossipMenu {
                player: pg,
                text_id,
                sender: me,
            });
        }
        CH::GossipSelect => {
            ctx.handled = true;
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| p.guid) else {
                return;
            };
            let a = &mut ctx.actions;
            match ctx.gossip_action {
                GOSSIP_ACTION_INFO_DEF => {
                    p_talk(a, me, TALK_MAGGOTBREATH_ITERATING, Some(pg));
                    p_cast(a, pg, pg, SPELL_SUMMON_FORSAKEN_BAT, true);
                }
                x if x == GOSSIP_ACTION_INFO_DEF + 1 => {
                    p_note(a, "send_taxi_menu", format!("player={pg} npc={me}"));
                }
                _ => {}
            }
            a.push(Act::CloseGossipMenu { player: pg });
        }
        _ => {}
    }
}

fn bat_set_bar(me: ObjectGuid, a: &mut Vec<Act>, slot0: u32, slot1: u32) {
    with_state(me, |st| {
        st.u32_slots[0] = slot0;
        st.u32_slots[1] = slot1;
    });
    p_note(
        a,
        "vehicle_action_bar",
        format!("target={me} slot0={slot0} slot1={slot1}"),
    );
}

fn bat_go_home(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let saved = with_state(me, |st| st.guid_slots[0]);
    let player = (!saved.is_empty())
        .then_some(saved)
        .or_else(|| ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid));
    let Some(pg) = player else { return };
    let a = &mut ctx.actions;
    p_note(a, "pause_and_clear_movement", format!("target={me}"));
    p_note(
        a,
        "set_speed",
        format!("target={me} move_type=run speed=35.78791"),
    );
    p_wp(a, me, PATH_BAT_TO_HOME);
    bat_set_bar(me, a, 0, 0);
    p_note(a, "vehicle_spell_initialize", format!("player={pg}"));
    p_talk(a, me, TALK_BAT_GOING_HOME, Some(pg));
}

fn bat_waypoint(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (saved_pg, kills) = with_state(me, |st| (st.guid_slots[0], st.u32_slots[2]));
    let actor_info = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player)
        .map(|p| (p.guid, p.has_active_quest(QUEST_ITERATING_UPON_SUCCESS)));
    let pg = (!saved_pg.is_empty())
        .then_some(saved_pg)
        .or_else(|| actor_info.map(|(g, _)| g));
    let key = (path_id(ctx), ctx.movement_point_id);
    let a = &mut ctx.actions;
    match key {
        (PATH_BAT_TO_LAKE, WAYPOINT_LAST_POINT_TO_LAKE) => {
            p_note(
                a,
                "set_speed",
                format!("target={me} move_type=run speed=17.982668"),
            );
            p_wp(a, me, PATH_BAT_AROUND_LAKE);
            bat_set_bar(me, a, SPELL_BLIGHT_CONCOCTION, SPELL_GO_HOME);
            if let Some(p) = pg {
                p_talk(a, me, TALK_BAT_ARRIVED_TO_ISLE, Some(p));
                p_note(a, "vehicle_spell_initialize", format!("player={p}"));
            }
        }
        (PATH_BAT_AROUND_LAKE, WAYPOINT_LAST_POINT_AROUND_LAKE) => {
            let keep_loop = actor_info.map_or(kills < DATA_ITERATING_QUEST_REQ, |(_, hq)| hq);
            if pg.is_some() && keep_loop {
                p_wp(a, me, PATH_BAT_AROUND_LAKE);
            }
        }
        (PATH_BAT_TO_HOME, WAYPOINT_LAST_POINT_TO_HOME) => {
            p_note(a, "vehicle_remove_all_passengers", format!("target={me}"));
            a.push(Act::DespawnSelf { delay_ms: 0 });
        }
        _ => {}
    }
}

/// C++ `npc_silverpine_forsaken_bat` (`zone_silverpine_forest.cpp:1418-1590`).
fn forsaken_bat_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => bat_set_bar(me, &mut ctx.actions, SPELL_BLIGHT_CONCOCTION, 0),
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.u32_slots[0] = SPELL_BLIGHT_CONCOCTION;
            st.u32_slots[1] = 0;
        }),
        CH::IsSummonedBy => {
            let pg = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| p.guid);
            with_state(me, |st| {
                if let Some(g) = pg {
                    st.guid_slots[0] = g;
                }
                if st.u32_slots[0] == 0 && st.u32_slots[1] == 0 {
                    st.u32_slots[0] = SPELL_BLIGHT_CONCOCTION;
                }
            });
            p_note(
                &mut ctx.actions,
                "set_disable_gravity",
                format!("target={me} enabled=true"),
            );
        }
        CH::PassengerBoarded if ctx.apply => {
            let Some((pg, true)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|p| (p.guid, p.has_active_quest(QUEST_ITERATING_UPON_SUCCESS)))
            else {
                return;
            };
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.schedule_event(EVENT_CHECK_FINISH_ITERATING, 500);
            });
            let a = &mut ctx.actions;
            a.push(Act::KillCredit {
                player: pg,
                creature_entry: NPC_BAT_HANDLER_MAGGOTBREATH,
            });
            p_uflags(a, me, UnitFlags::UNINTERACTIBLE, true);
            p_note(
                a,
                "set_speed",
                format!("target={me} move_type=run speed=17.794235"),
            );
            p_wp(a, me, PATH_BAT_TO_LAKE);
        }
        CH::WaypointReached => bat_waypoint(ctx),
        CH::SpellHit if ctx.spell_id == SPELL_GO_HOME => bat_go_home(ctx),
        CH::DoAction if ctx.action_id == ACTION_GO_HOME => bat_go_home(ctx),
        CH::SetData if ctx.data_id == NPC_VILE_FIN_ORACLE || ctx.data_id == 1 => {
            with_state(me, |st| st.u32_slots[2] = ctx.data_value);
        }
        CH::UpdateAi => {
            let (due, pg, kills) = with_state(me, |st| {
                (
                    st.update_events(ctx.diff_ms),
                    st.guid_slots[0],
                    st.u32_slots[2],
                )
            });
            if due.contains(&EVENT_CHECK_FINISH_ITERATING) && !pg.is_empty() {
                if kills == DATA_ITERATING_QUEST_REQ {
                    p_cast(&mut ctx.actions, pg, me, SPELL_GO_HOME, true);
                } else {
                    sched(me, EVENT_CHECK_FINISH_ITERATING, 500);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `go_silverpine_abandoned_outhouse` (`zone_silverpine_forest.cpp:1600-1616`).
fn abandoned_outhouse_go(ctx: &mut GoCtx, hook: GH) {
    let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| p.guid) else {
        return;
    };
    match hook {
        GH::OnQuestAccept if ctx.quest_id == QUEST_WAITING_TO_EXSANGUINATE => {
            ctx.push_action(Act::cast_spell(
                pg,
                pg,
                SPELL_SUMMON_DEATHSTALKER_YORICK,
                true,
            ));
        }
        GH::OnGossipSelect => {
            ctx.push_action(Act::cast_spell(
                pg,
                pg,
                SPELL_SUMMON_DEATHSTALKER_YORICK,
                true,
            ));
            ctx.push_action(Act::CloseGossipMenu { player: pg });
            ctx.handled = false;
        }
        _ => {}
    }
}

fn yorick_summoner(ctx: &Ctx, st_guid: ObjectGuid) -> Option<ObjectGuid> {
    ctx.creature
        .owner_guid
        .filter(|g| !g.is_empty())
        .or_else(|| (!st_guid.is_empty()).then_some(st_guid))
}

fn yorick_do_action(ctx: &mut Ctx, action_id: i32) {
    let me = ctx.creature.guid;
    let a = &mut ctx.actions;
    match action_id {
        ACTION_RANE_JUMP_DEATH => {
            p_note(
                a,
                "set_disable_gravity",
                format!("target={me} enabled=true"),
            );
            sched(me, EVENT_RANE_LAST_MOVE, 10);
        }
        ACTION_RANE_SKIP_PATH => {
            p_note(a, "pause_and_clear_movement", format!("target={me}"));
            with_state(me, |st| {
                st.clear_events();
                st.schedule_event(EVENT_RANE_SKIPS_PATH, 250);
            });
        }
        _ => {}
    }
}

fn yorick_cache_nearby(ctx: &Ctx, summoner: ObjectGuid) {
    if let Some(ag) = near_actor(ctx, 30.0, |a| {
        a.is_creature
            && matches!(
                a.entry,
                NPC_ARMOIRE_SUMMONED | NPC_PACKLEADER_IVAR_BLOODFANG
            )
            && a.owner_guid == Some(summoner)
    })
    .map(|a| a.guid)
    {
        with_state(ctx.creature.guid, |st| upsert_tracked(st, ag));
    }
}

fn yorick_bind_armoire(ctx: &mut Ctx, summoner: ObjectGuid) {
    let me = ctx.creature.guid;
    yorick_cache_nearby(ctx, summoner);
    let newly_bound_armoire = with_state(me, |st| {
        if st.guid_slots[2].is_empty()
            && let Some(bg) = find_tracked(st, NPC_PACKLEADER_IVAR_BLOODFANG)
        {
            st.guid_slots[2] = bg;
        }
        let mut bound = None;
        if st.guid_slots[1].is_empty()
            && let Some(ag) = find_tracked(st, NPC_ARMOIRE_SUMMONED)
        {
            st.guid_slots[1] = ag;
            bound = Some(ag);
        }
        if st.guid_slots[2].is_empty() || st.guid_slots[1].is_empty() {
            st.schedule_event(EVENT_SET_GUID_FOR_ARMOIRE, 1_000);
        }
        bound
    });
    if let Some(armoire) = newly_bound_armoire {
        ctx.push_action(Act::SetGuidData {
            target: armoire,
            id: entry_or(ctx, NPC_DEATHSTALKER_RANE_YORICK),
            guid: me,
        });
    }
}

fn yorick_run_event(ctx: &mut Ctx, ev: u32, summoner: ObjectGuid) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match ev {
        EVENT_START_QUEST_EXSANGUINATE => {
            p_talk(
                &mut ctx.actions,
                me,
                TALK_YORICK_EXSANGUINATE_SUMMON,
                Some(summoner),
            );
            sched(me, EVENT_START_QUEST_EXSANGUINATE + 1, 1_500);
        }
        2 => p_wp(&mut ctx.actions, me, PATH_YORICK_UP),
        EVENT_WAIT_FOR_PLAYER_EXSANGUINATE => {
            let close = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == summoner)
                .is_some_and(|s| dist_2d(s.position, pos) <= 5.0);
            with_state(me, |st| {
                if close && !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(EVENT_RANE_TALK_TO_PLAYER, 1_000);
                } else {
                    st.schedule_event(EVENT_WAIT_FOR_PLAYER_EXSANGUINATE, 1_000);
                }
            });
        }
        EVENT_RANE_TALK_TO_PLAYER => {
            p_talk(
                &mut ctx.actions,
                me,
                TALK_YORICK_EXSANGUINATE_HIDE,
                Some(summoner),
            );
            with_state(me, |st| {
                st.schedule_event(EVENT_RANE_HIDE, 3_000);
                st.schedule_event(EVENT_SET_GUID_FOR_ARMOIRE, 1_000);
            });
        }
        EVENT_RANE_HIDE => p_wp(&mut ctx.actions, me, PATH_YORICK_HIDE),
        EVENT_SET_GUID_FOR_ARMOIRE => yorick_bind_armoire(ctx, summoner),
        EVENT_RANE_LAST_MOVE => {
            let a = &mut ctx.actions;
            p_move(a, me, 0, pos4(YORICK_DEATH_POS));
            p_note(
                a,
                "move_jump",
                format!("target={me} speed_xy=10.0 speed_z=10.0"),
            );
            p_cast(a, me, me, SPELL_PERMANENT_FEIGN_DEATH, false);
            sched(me, EVENT_RANE_LAST_MOVE + 1, 2_000);
        }
        8 => p_note(
            &mut ctx.actions,
            "set_disable_gravity",
            format!("target={me} enabled=false"),
        ),
        EVENT_RANE_SKIPS_PATH => {
            let a = &mut ctx.actions;
            p_move(a, me, 0, pos4(YORICK_READY_POS));
            p_note(a, "near_teleport_to", format!("target={me}"));
            sched(me, EVENT_RANE_SKIPS_PATH + 1, 250);
        }
        10 => {
            let a = &mut ctx.actions;
            p_cast(a, me, me, SPELL_STEALTH, false);
            p_uflags(a, me, UnitFlags::UNINTERACTIBLE, true);
            sched(me, EVENT_SET_GUID_FOR_ARMOIRE, 500);
        }
        _ => {}
    }
}

fn yorick_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (saved_sum, skipped) = with_state(me, |st| (st.guid_slots[0], st.has_flag(1)));
    let Some(summoner) = yorick_summoner(ctx, saved_sum) else {
        return;
    };
    let sum_auras = ctx.actor.as_ref().filter(|a| a.guid == summoner).map(|s| {
        (
            s.has_aura(SPELL_SUMMON_DEATHSTALKER_YORICK),
            s.has_aura(SPELL_HIDDEN_IN_ARMOIRE),
        )
    });
    if let Some((has_summon_aura, _)) = sum_auras
        && !has_summon_aura
    {
        ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
    }
    if !skipped && let Some((_, true)) = sum_auras {
        with_state(me, |st| st.set_flag(1, true));
        yorick_do_action(ctx, ACTION_RANE_SKIP_PATH);
        return;
    }
    let due = with_state(me, |st| st.update_events(ctx.diff_ms));
    for ev in due {
        yorick_run_event(ctx, ev, summoner);
    }
}

/// C++ `npc_silverpine_deathstalker_rane_yorick`
/// (`zone_silverpine_forest.cpp:1657-1857`).
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
fn rane_yorick_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared => p_energy_100(&mut ctx.actions, me),
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.set_flag(0, false);
            st.set_flag(1, false);
            st.guid_slots[1] = ObjectGuid::EMPTY;
            st.guid_slots[2] = ObjectGuid::EMPTY;
        }),
        CH::IsSummonedBy => {
            let Some((sg, sp)) = ctx.actor.as_ref().map(|a| (a.guid, a.position)) else {
                return;
            };
            with_state(me, |st| {
                st.guid_slots[0] = sg;
                st.schedule_event(EVENT_START_QUEST_EXSANGUINATE, 1_000);
            });
            p_move(&mut ctx.actions, me, POINT_ID_FACING, pos_facing(pos, sp));
        }
        CH::MoveInLineOfSight => {
            let saved = with_state(me, |st| st.guid_slots[0]);
            if let Some(sum) = yorick_summoner(ctx, saved) {
                yorick_cache_nearby(ctx, sum);
            }
        }
        CH::SetGuidData
            if matches!(
                if ctx.data_id != 0 {
                    ctx.data_id
                } else {
                    ctx.data_guid.entry()
                },
                NPC_ARMOIRE_SUMMONED | NPC_PACKLEADER_IVAR_BLOODFANG
            ) =>
        {
            with_state(me, |st| upsert_tracked(st, ctx.data_guid));
        }
        CH::WaypointReached => match (path_id(ctx), ctx.movement_point_id) {
            (PATH_YORICK_UP, WAYPOINT_CLOSE_TO_ARMOIRE) => {
                sched(me, EVENT_WAIT_FOR_PLAYER_EXSANGUINATE, 1_000);
            }
            (PATH_YORICK_HIDE, WAYPOINT_HIDDEN_NEXT_TO_ARMOIRE) => {
                let a = &mut ctx.actions;
                p_move(
                    a,
                    me,
                    POINT_ID_FACING,
                    Position::new(pos.x, pos.y, pos.z, 4.6425757),
                );
                p_cast(a, me, me, SPELL_STEALTH, false);
                p_uflags(a, me, UnitFlags::UNINTERACTIBLE, true);
                with_state(me, |st| st.set_flag(1, true));
            }
            _ => {}
        },
        CH::DoAction => yorick_do_action(ctx, ctx.action_id),
        CH::UpdateAi => yorick_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn exsanguinate_actor_ai(
    ctx: &mut Ctx,
    hook: CH,
    default_entry: u32,
    armoire_range: f32,
    exit_path: u32,
    despawn_wp: u32,
) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => p_react(&mut ctx.actions, me, REACT_PASSIVE),
        CH::MoveInLineOfSight => {
            if let Some(ag) = near_actor(ctx, armoire_range, |a| {
                a.is_creature && a.is_alive && a.entry == NPC_ARMOIRE_SUMMONED
            })
            .map(|a| a.guid)
            {
                with_state(me, |st| st.guid_slots[0] = ag);
            }
        }
        CH::SetGuidData
            if ctx.data_id == NPC_ARMOIRE_SUMMONED
                || ctx.data_guid.entry() == NPC_ARMOIRE_SUMMONED =>
        {
            with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
        }
        CH::IsSummonedBy => {
            let cached = with_state(me, |st| st.guid_slots[0]);
            let arm = near_actor(ctx, armoire_range, |a| {
                a.is_creature && a.is_alive && a.entry == NPC_ARMOIRE_SUMMONED
            })
            .map(|a| a.guid)
            .or_else(|| {
                (ctx.data_guid.entry() == NPC_ARMOIRE_SUMMONED && !ctx.data_guid.is_empty())
                    .then_some(ctx.data_guid)
            })
            .or_else(|| (!cached.is_empty()).then_some(cached));
            if let Some(target) = arm {
                ctx.push_action(Act::SetGuidData {
                    target,
                    id: entry_or(ctx, default_entry),
                    guid: me,
                });
            }
        }
        CH::WaypointReached if path_id(ctx) == exit_path && ctx.movement_point_id == despawn_wp => {
            ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_lord_darius_crowley_exsanguinate`
/// (`zone_silverpine_forest.cpp:2522-2545`).
fn crowley_exsanguinate_ai(ctx: &mut Ctx, hook: CH) {
    exsanguinate_actor_ai(
        ctx,
        hook,
        NPC_LORD_DARIUS_CROWLEY,
        100.0,
        PATH_CROWLEY_EXIT,
        WAYPOINT_ON_CROWLEY_DESPAWN,
    );
}

/// C++ `npc_silverpine_packleader_ivar_bloodfang_exsanguinate`
/// (`zone_silverpine_forest.cpp:2553-2576`).
fn bloodfang_exsanguinate_ai(ctx: &mut Ctx, hook: CH) {
    exsanguinate_actor_ai(
        ctx,
        hook,
        NPC_PACKLEADER_IVAR_BLOODFANG,
        30.0,
        PATH_BLOODFANG_EXIT,
        WAYPOINT_ON_BLOODFANG_DESPAWN,
    );
}

/// Register Maggotbreath, Forsaken Bat, Outhouse, Yorick, Crowley, and Bloodfang.
pub(super) fn register_silverpine_a3(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipHello as Gh, GossipSelect as Gs,
        IsSummonedBy as Is, JustAppeared as Ja, MoveInLineOfSight as Los, PassengerBoarded as Pb,
        Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh, UpdateAi as Ua,
        WaypointReached as Wr,
    };
    reg.register_creature_script(
        "npc_silverpine_bat_handler_maggotbreath",
        CreatureScriptHandlerLikeCpp::new(&[Gh, Gs], maggotbreath_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_forsaken_bat",
        CreatureScriptHandlerLikeCpp::new(
            &[Ja, Rs, Is, Pb, Wr, Sh, Da, Sd, Ua, Cr],
            forsaken_bat_ai,
        ),
    );
    reg.register_gameobject_script(
        "go_silverpine_abandoned_outhouse",
        GameObjectScriptHandlerLikeCpp::new(
            &[GH::OnQuestAccept, GH::OnGossipSelect],
            abandoned_outhouse_go,
        ),
    );
    reg.register_creature_script(
        "npc_silverpine_deathstalker_rane_yorick",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Is, Los, Sg, Wr, Da, Ua, Cr], rane_yorick_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_lord_darius_crowley_exsanguinate",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Los, Sg, Is, Wr, Cr], crowley_exsanguinate_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_packleader_ivar_bloodfang_exsanguinate",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Los, Sg, Is, Wr, Cr], bloodfang_exsanguinate_ai),
    );
}
