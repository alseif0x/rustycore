// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 2 of 6):
//! - `zone_borean_tundra.cpp` (`3`): `go_caribou_trap`, `go_mammoth_trap`,
//!   `npc_bloodmage_laurith`
//! - `zone_howling_fjord.cpp` (`1`): `npc_daegarn`

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
};

use super::northrend_a1::{
    POINT_ID_FACING, cache_pos, despawn_target, move_point, note, pos_facing, read_pos, set_walk,
    summon, talk, unit_entry,
};

const GO_STATE_ACTIVE: i8 = 0;
const GO_STATE_READY: i8 = 1;
const GO_LOOT_READY: u8 = 1;

// ---- Quest 11865: Caribou Trap (`zone_borean_tundra.cpp:174-296`) ----
const EV_FUR_SPAWN: u32 = 1;
const EV_SPAWN_TRAPPER: u32 = 2;
const EV_TRAPPER_MOVE: u32 = 3;
const EV_TRAPPER_TEXT: u32 = 4;
const EV_TRAPPER_LOOT: u32 = 5;
const EV_FUR_DESPAWN: u32 = 6;
const EV_TRAPPER_DIE: u32 = 7;
const EV_DESPAWN_ALL: u32 = 8;
const GO_HIGH_QUALITY_FUR: u32 = 187_983;
const NPC_NESINGWARY_TRAPPER: u32 = 25_835;
const SPELL_PLACE_FAKE_FUR: u32 = 46_085;
const SPELL_TRAPPED: u32 = 46_104;
const EMOTE_ONESHOT_LOOT: u32 = 381;

// ---- Quest 11876: Mammoth Trap (`zone_borean_tundra.cpp:303-413`) ----
const EV_FIND_MAMMOTH: u32 = 1;
const EV_FACE_PLAYER: u32 = 2;
const EV_QUEST_CREDIT: u32 = 3;
const EV_MAMMOTH_TEXT: u32 = 4;
const EV_MAMMOTH_MOVE: u32 = 5;
const EV_MAMMOTH_DESPAWN: u32 = 6;
const EV_MAMMOTH_RESPAWN: u32 = 8;
const NPC_TRAPPED_MAMMOTH: u32 = 25_850;
const SPELL_SMASH_TRAP: u32 = 46_201;

// ---- Bloodmage Laurith (`zone_borean_tundra.cpp:1258-1332`) ----
const EV_LAURITH_TALK: u32 = 1;
const EV_LAURITH_RESET_ORIENTATION: u32 = 2;

// ---- Howling Fjord: Daegarn (`zone_howling_fjord.cpp:37-203`) ----
const QUEST_DEFEAT_AT_RING: u32 = 11_300;
const NPC_FIRJUS: u32 = 24_213;
const NPC_JLARBORN: u32 = 24_215;
const NPC_YOROS: u32 = 24_214;
const NPC_OLUF: u32 = 23_931;
const EV_DAEGARN_SAY: u32 = 1;
const EV_DAEGARN_CHECK: u32 = 2;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const DAEGARN_SUMMON_POS: [f32; 4] = [838.81, -4678.06, -94.182, 0.0];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const DAEGARN_CENTER_POS: [f32; 4] = [801.88, -4721.87, -96.143, 0.0];

fn caribou_cache_actor(go_guid: ObjectGuid, actor: Option<(ObjectGuid, u32, Position)>) {
    let Some((ag, entry, pos)) = actor else {
        return;
    };
    if ag.is_empty() {
        return;
    }
    if entry == GO_HIGH_QUALITY_FUR {
        with_state(go_guid, |st| st.guid_slots[1] = ag);
    } else if entry == NPC_NESINGWARY_TRAPPER {
        with_state(go_guid, |st| {
            st.guid_slots[2] = ag;
            (
                st.f32_slots[0],
                st.f32_slots[1],
                st.f32_slots[2],
                st.f32_slots[3],
            ) = (pos.x, pos.y, pos.z, pos.orientation);
            st.set_flag(1, true);
        });
    }
}

fn caribou_event_early(
    ctx: &mut GoCtx,
    ev: u32,
    trapper: ObjectGuid,
    trapper_pos: Option<Position>,
) {
    let go_guid = ctx.go_guid;
    match ev {
        EV_FUR_SPAWN => {
            ctx.push_action(Act::SpawnGameObject {
                summoner: go_guid,
                entry: GO_HIGH_QUALITY_FUR,
                position: ctx.position,
                despawn_secs: 20,
            });
            ctx.push_action(Act::CustomNote {
                tag: "go_quaternion",
                detail: "x=0.0 y=0.0 z=0.77162457 w=0.63607824".to_owned(),
            });
            with_state(go_guid, |st| st.schedule_event(EV_SPAWN_TRAPPER, 1_000));
        }
        EV_SPAWN_TRAPPER => {
            let sp = pos_facing(ctx.position.point_at_distance(21.0, 0.0), ctx.position);
            with_state(go_guid, |st| {
                (
                    st.f32_slots[0],
                    st.f32_slots[1],
                    st.f32_slots[2],
                    st.f32_slots[3],
                ) = (sp.x, sp.y, sp.z, sp.orientation);
                st.set_flag(1, true);
                st.schedule_event(EV_TRAPPER_MOVE, 1_000);
            });
            ctx.push_action(Act::SummonCreature {
                summoner: go_guid,
                entry: NPC_NESINGWARY_TRAPPER,
                position: sp,
                despawn_ms: 6_000,
                summon_type: TempSummonType::DeadDespawn as u8,
            });
        }
        EV_TRAPPER_MOVE => {
            if !trapper.is_empty() {
                let base = trapper_pos.unwrap_or(ctx.position);
                ctx.push_action(Act::MovePoint {
                    target: trapper,
                    point_id: 0,
                    destination: base.point_at_distance(20.0, 0.0),
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_TRAPPER_TEXT, 5_000));
        }
        EV_TRAPPER_TEXT => {
            if !trapper.is_empty() {
                ctx.push_action(Act::Talk {
                    speaker: trapper,
                    text_id: 0,
                    target: None,
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_TRAPPER_LOOT, 2_000));
        }
        _ => {}
    }
}

fn caribou_event_late(ctx: &mut GoCtx, ev: u32, guids: (ObjectGuid, ObjectGuid, ObjectGuid)) {
    let (go_guid, (player, fur, trapper)) = (ctx.go_guid, guids);
    match ev {
        EV_TRAPPER_LOOT => {
            if !trapper.is_empty() {
                ctx.push_action(Act::Emote {
                    target: trapper,
                    emote_id: EMOTE_ONESHOT_LOOT,
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_FUR_DESPAWN, 1_000));
        }
        EV_FUR_DESPAWN => {
            if !fur.is_empty() {
                ctx.push_action(Act::DespawnGameObject {
                    go_guid: fur,
                    delay_secs: 0,
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_TRAPPER_DIE, 1_000));
        }
        EV_TRAPPER_DIE => {
            ctx.push_action(Act::SetGoState {
                go_guid,
                state: GO_STATE_ACTIVE,
            });
            if !trapper.is_empty() {
                if !player.is_empty() {
                    ctx.push_action(Act::KillCredit {
                        player,
                        creature_entry: NPC_NESINGWARY_TRAPPER,
                    });
                }
                ctx.push_action(Act::cast_spell(trapper, trapper, SPELL_TRAPPED, false));
            }
            with_state(go_guid, |st| st.schedule_event(EV_DESPAWN_ALL, 1_000));
        }
        EV_DESPAWN_ALL => {
            if !trapper.is_empty() {
                ctx.push_action(Act::DespawnTarget {
                    target: trapper,
                    delay_ms: 0,
                });
            }
            ctx.push_action(Act::DespawnGameObject {
                go_guid,
                delay_secs: 0,
            });
            ctx.push_action(Act::CustomNote {
                tag: "go_respawn_time",
                detail: format!("go={go_guid} respawn_secs=50"),
            });
            let _ = cleanup_state(go_guid);
        }
        _ => {}
    }
}

/// C++ `go_caribou_trap` (`zone_borean_tundra.cpp:195-296`).
pub(super) fn go_caribou_trap(ctx: &mut GoCtx, hook: GH) {
    let go_guid = ctx.go_guid;
    let actor = ctx
        .actor
        .as_ref()
        .map(|a| (a.guid, unit_entry(a), a.position));
    match hook {
        GH::DoAction if ctx.action_id == 0 => {
            with_state(go_guid, EntityState::reset);
            ctx.push_action(Act::SetGoState {
                go_guid,
                state: GO_STATE_READY,
            });
        }
        GH::OnLootStateChanged if ctx.loot_state == GO_LOOT_READY => {
            if !with_state(go_guid, |st| st.has_flag(0)) {
                ctx.push_action(Act::SetGoState {
                    go_guid,
                    state: GO_STATE_READY,
                });
            }
        }
        GH::SetData => caribou_cache_actor(go_guid, actor),
        GH::SpellHit if ctx.spell_id == SPELL_PLACE_FAKE_FUR => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            let started = with_state(go_guid, |st| {
                if st.has_flag(0) {
                    return false;
                }
                st.guid_slots[0] = pg;
                st.set_flag(0, true);
                st.schedule_event(EV_FUR_SPAWN, 1_000);
                true
            });
            ctx.handled = started;
        }
        GH::UpdateAi => {
            caribou_cache_actor(go_guid, actor);
            let snap = with_state(go_guid, |st| {
                if !st.has_flag(0) {
                    return None;
                }
                let due = st.update_events(ctx.diff_ms);
                let pos = st.has_flag(1).then(|| {
                    Position::new(
                        st.f32_slots[0],
                        st.f32_slots[1],
                        st.f32_slots[2],
                        st.f32_slots[3],
                    )
                });
                Some((
                    due,
                    (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2]),
                    pos,
                ))
            });
            if let Some((due, guids, t_pos)) = snap {
                for ev in due {
                    if ev <= EV_TRAPPER_TEXT {
                        caribou_event_early(ctx, ev, guids.2, t_pos);
                    } else {
                        caribou_event_late(ctx, ev, guids);
                    }
                }
            }
        }
        _ => {}
    }
}

fn mammoth_trap_reset(ctx: &mut GoCtx) {
    let go_guid = ctx.go_guid;
    with_state(go_guid, |st| {
        st.clear_events();
        st.set_flag(0, true);
        st.set_flag(1, true);
        st.set_flag(3, false);
        st.schedule_event(EV_FIND_MAMMOTH, 1_000);
    });
    ctx.push_action(Act::SetGoState {
        go_guid,
        state: GO_STATE_ACTIVE,
    });
}

fn mammoth_event_early(
    ctx: &mut GoCtx,
    ev: u32,
    guids: (ObjectGuid, ObjectGuid),
    near_mammoth: Option<(ObjectGuid, Position)>,
    cached: (Position, f32),
) {
    let (go_guid, (player, mammoth), (m_pos, face_angle)) = (ctx.go_guid, guids, cached);
    match ev {
        EV_FIND_MAMMOTH => {
            if let Some((mg, mp)) = near_mammoth {
                with_state(go_guid, |st| {
                    st.guid_slots[1] = mg;
                    cache_pos(st, mp, 2);
                    st.set_flag(0, false);
                });
            } else if !mammoth.is_empty() {
                with_state(go_guid, |st| st.set_flag(0, false));
            }
        }
        EV_FACE_PLAYER => {
            if !mammoth.is_empty() && !player.is_empty() {
                let angle = ctx
                    .actor
                    .as_ref()
                    .filter(|a| a.guid == player)
                    .map_or(face_angle, |p| m_pos.angle_to(&p.position));
                ctx.push_action(Act::SetStandState {
                    target: mammoth,
                    stand_state: UnitStandStateType::Stand as u8,
                });
                ctx.push_action(Act::MovePoint {
                    target: mammoth,
                    point_id: POINT_ID_FACING,
                    destination: Position::new(m_pos.x, m_pos.y, m_pos.z, angle),
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_QUEST_CREDIT, 1_000));
        }
        EV_QUEST_CREDIT => {
            if !player.is_empty() {
                ctx.push_action(Act::KillCredit {
                    player,
                    creature_entry: NPC_TRAPPED_MAMMOTH,
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_MAMMOTH_TEXT, 1_000));
        }
        EV_MAMMOTH_TEXT => {
            if !mammoth.is_empty() {
                ctx.push_action(Act::Talk {
                    speaker: mammoth,
                    text_id: 0,
                    target: None,
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_MAMMOTH_MOVE, 2_000));
        }
        _ => {}
    }
}

fn mammoth_event_late(
    ctx: &mut GoCtx,
    ev: u32,
    mammoth: ObjectGuid,
    m_pos: Position,
    near_mammoth: Option<(ObjectGuid, Position)>,
) {
    let go_guid = ctx.go_guid;
    match ev {
        EV_MAMMOTH_MOVE => {
            if !mammoth.is_empty() {
                ctx.push_action(Act::MovePoint {
                    target: mammoth,
                    point_id: 0,
                    destination: m_pos.point_at_distance(50.0, ctx.position.orientation),
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_MAMMOTH_DESPAWN, 9_000));
        }
        EV_MAMMOTH_DESPAWN => {
            if !mammoth.is_empty() {
                ctx.push_action(Act::DespawnTarget {
                    target: mammoth,
                    delay_ms: 0,
                });
                ctx.push_action(Act::CustomNote {
                    tag: "creature_respawn_time",
                    detail: format!("target={mammoth} respawn_secs=120"),
                });
            }
            with_state(go_guid, |st| st.schedule_event(EV_MAMMOTH_RESPAWN, 5_000));
        }
        EV_MAMMOTH_RESPAWN => {
            if near_mammoth.is_some() {
                mammoth_trap_reset(ctx);
            } else {
                with_state(go_guid, |st| st.schedule_event(EV_MAMMOTH_RESPAWN, 5_000));
            }
        }
        _ => {}
    }
}

/// C++ `go_mammoth_trap` (`zone_borean_tundra.cpp:321-413`).
pub(super) fn go_mammoth_trap(ctx: &mut GoCtx, hook: GH) {
    let (go_guid, go_pos) = (ctx.go_guid, ctx.position);
    let near_mammoth = ctx
        .actor
        .as_ref()
        .filter(|a| {
            a.is_creature
                && a.is_alive
                && unit_entry(a) == NPC_TRAPPED_MAMMOTH
                && dist_3d(go_pos, a.position) <= 1.0
        })
        .map(|a| (a.guid, a.position));
    match hook {
        GH::DoAction if ctx.action_id == 0 => mammoth_trap_reset(ctx),
        GH::OnLootStateChanged if ctx.loot_state == GO_LOOT_READY => {
            if !with_state(go_guid, |st| st.has_flag(1)) {
                mammoth_trap_reset(ctx);
            }
        }
        GH::SetData => {
            if let Some((mg, mp)) = near_mammoth {
                with_state(go_guid, |st| {
                    st.guid_slots[1] = mg;
                    cache_pos(st, mp, 2);
                });
            }
        }
        GH::SpellHit if ctx.spell_id == SPELL_SMASH_TRAP => {
            let Some((pg, pp)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|a| (a.guid, a.position))
            else {
                return;
            };
            if ctx.go_state == GO_STATE_READY {
                return;
            }
            let started = with_state(go_guid, |st| {
                if st.has_flag(3) {
                    return false;
                }
                let origin = read_pos(st, 2).unwrap_or(go_pos);
                st.guid_slots[0] = pg;
                st.f32_slots[3] = origin.angle_to(&pp);
                st.set_flag(0, true);
                st.set_flag(1, true);
                st.set_flag(3, true);
                st.schedule_event(EV_FACE_PLAYER, 1_000);
                true
            });
            if started {
                ctx.push_action(Act::SetGoState {
                    go_guid,
                    state: GO_STATE_READY,
                });
                ctx.handled = true;
            }
        }
        GH::UpdateAi => {
            let snap = with_state(go_guid, |st| {
                if !st.has_flag(0) {
                    return None;
                }
                let due = st.update_events(ctx.diff_ms);
                let m_pos = read_pos(st, 2).unwrap_or(go_pos);
                Some((
                    due,
                    (st.guid_slots[0], st.guid_slots[1]),
                    (m_pos, st.f32_slots[3]),
                ))
            });
            if let Some((due, guids, cached)) = snap {
                for ev in due {
                    if ev <= EV_MAMMOTH_TEXT {
                        mammoth_event_early(ctx, ev, guids, near_mammoth, cached);
                    } else {
                        mammoth_event_late(ctx, ev, guids.1, cached.0, near_mammoth);
                    }
                }
            }
        }
        _ => {}
    }
}

/// C++ `npc_bloodmage_laurith` (`zone_borean_tundra.cpp:1282-1332`).
pub(super) fn npc_bloodmage_laurith(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared => with_state(me, |st| {
            st.f32_slots[0] = pos.orientation;
            st.set_flag(0, true);
        }),
        CH::Reset => with_state(me, |st| {
            if !st.has_flag(0) {
                st.f32_slots[0] = pos.orientation;
                st.set_flag(0, true);
            }
            st.clear_events();
            st.guid_slots[0] = ObjectGuid::EMPTY;
        }),
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let pg = ctx.data_guid;
            let accepted = with_state(me, |st| {
                if !st.guid_slots[0].is_empty() {
                    return false;
                }
                if !st.has_flag(0) {
                    st.f32_slots[0] = pos.orientation;
                    st.set_flag(0, true);
                }
                st.guid_slots[0] = pg;
                st.schedule_event(EV_LAURITH_TALK, 1_000);
                true
            });
            if accepted
                && let Some(p_pos) = ctx
                    .actor
                    .as_ref()
                    .filter(|a| a.is_player && a.guid == pg)
                    .map(|a| a.position)
            {
                move_point(ctx, me, POINT_ID_FACING, pos_facing(pos, p_pos));
            }
        }
        CH::UpdateAi if !ctx.creature.in_combat => {
            let (due, pg, home_o) = with_state(me, |st| {
                let events = st.update_events(ctx.diff_ms);
                let player = st.guid_slots[0];
                if events.contains(&EV_LAURITH_TALK) {
                    st.guid_slots[0] = ObjectGuid::EMPTY;
                    st.schedule_event(EV_LAURITH_RESET_ORIENTATION, 5_000);
                }
                let o = if st.has_flag(0) {
                    st.f32_slots[0]
                } else {
                    pos.orientation
                };
                (events, player, o)
            });
            for ev in due {
                if ev == EV_LAURITH_TALK && !pg.is_empty() {
                    talk(ctx, me, 0, Some(pg));
                } else if ev == EV_LAURITH_RESET_ORIENTATION {
                    move_point(
                        ctx,
                        me,
                        POINT_ID_FACING,
                        Position::new(pos.x, pos.y, pos.z, home_o),
                    );
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn daegarn_reset(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let old_summons = with_state(me, |st| {
        let prev = st.tracked_guids.clone();
        st.reset();
        st.schedule_event(EV_DAEGARN_SAY, 40_000);
        prev
    });
    for g in old_summons {
        despawn_target(ctx, g, 0);
    }
}

fn daegarn_summon_gladiator(ctx: &mut Ctx, entry: u32) {
    let [x, y, z, o] = DAEGARN_SUMMON_POS;
    summon(
        ctx,
        entry,
        Position::new(x, y, z, o),
        30_000,
        TempSummonType::TimedDespawnOutOfCombat,
    );
}

fn daegarn_quest_accept(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
        return;
    };
    let prev = with_state(me, |st| {
        if st.has_flag(0) {
            return None;
        }
        let old = st.tracked_guids.clone();
        st.set_flag(0, true);
        st.guid_slots[0] = pg;
        st.clear_events();
        st.clear_tracked_guids();
        st.schedule_event(EV_DAEGARN_CHECK, 20_000);
        Some(old)
    });
    let Some(old_summons) = prev else {
        return;
    };
    for g in old_summons {
        despawn_target(ctx, g, 0);
    }
    daegarn_summon_gladiator(ctx, NPC_FIRJUS);
}

fn daegarn_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, pg, has_summons) = with_state(me, |st| {
        (
            st.update_events(ctx.diff_ms),
            st.guid_slots[0],
            !st.tracked_guids.is_empty(),
        )
    });
    for ev in due {
        if ev == EV_DAEGARN_SAY {
            talk(ctx, me, 0, None);
            with_state(me, |st| st.schedule_event(EV_DAEGARN_SAY, 40_000));
        } else if ev == EV_DAEGARN_CHECK {
            let engaged = has_summons
                && !pg.is_empty()
                && ctx
                    .actor
                    .as_ref()
                    .is_some_and(|p| p.is_player && p.guid == pg && p.is_alive && p.in_combat);
            if engaged {
                with_state(me, |st| st.schedule_event(EV_DAEGARN_CHECK, 5_000));
            } else {
                daegarn_reset(ctx);
            }
        }
    }
}

/// C++ `npc_daegarn` (`zone_howling_fjord.cpp:54-203`).
pub(super) fn npc_daegarn(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => daegarn_reset(ctx),
        CH::QuestAccept if ctx.quest_id == QUEST_DEFEAT_AT_RING => daegarn_quest_accept(ctx),
        CH::JustSummoned => {
            let Some(sg) = ctx.actor.as_ref().filter(|a| a.is_creature).map(|a| a.guid) else {
                return;
            };
            let player_ok = with_state(me, |st| {
                let _ = st.track_guid_once(sg);
                !st.guid_slots[0].is_empty() && (ctx.data_id != 1 || ctx.data_value != 0)
            });
            if player_ok {
                let [x, y, z, o] = DAEGARN_CENTER_POS;
                set_walk(ctx, sg, false);
                note(
                    ctx,
                    "set_home_position",
                    format!("target={sg} x={x} y={y} z={z}"),
                );
                move_point(ctx, sg, 0, Position::new(x, y, z, o));
            } else {
                daegarn_reset(ctx);
            }
        }
        CH::SummonedCreatureDespawn => {
            let sg = ctx.actor.as_ref().map_or(ctx.data_guid, |a| a.guid);
            if !sg.is_empty() {
                with_state(me, |st| st.tracked_guids.retain(|&g| g != sg));
            }
        }
        CH::SummonedCreatureDies => {
            let Some((sg, entry)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_creature)
                .map(|a| (a.guid, unit_entry(a)))
            else {
                return;
            };
            with_state(me, |st| st.tracked_guids.retain(|&g| g != sg));
            match entry {
                NPC_FIRJUS => daegarn_summon_gladiator(ctx, NPC_JLARBORN),
                NPC_JLARBORN => daegarn_summon_gladiator(ctx, NPC_YOROS),
                NPC_YOROS => daegarn_summon_gladiator(ctx, NPC_OLUF),
                NPC_OLUF => daegarn_reset(ctx),
                _ => {}
            }
        }
        CH::UpdateAi => daegarn_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
