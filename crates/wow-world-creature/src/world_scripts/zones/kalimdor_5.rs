// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Kalimdor zone `WorldScript` ports from `TrinityCore` 3.4.3 (part 5):
//! - `zone_silithus.cpp` Eternal Board (`3`): `go_crystalline_tear`,
//!   `npc_anachronos_quest_trigger`, `npc_anachronos_the_ancient`

use std::f32::consts::PI;

use wow_constants::object::TempSummonType;
use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    GameObjectScriptHandlerLikeCpp,
};

use super::kalimdor_1::{
    EMOTE_ONESHOT_LIFTOFF, FACTION_FRIENDLY, cast, do_action, emote, group_event, link_go_creature,
    move_point, note, pos4, set_faction, set_nflags, set_stand, set_uflags, summon, talk,
};

const QUEST_ETERNAL_BOARD: u32 = 8_519;
const NPC_ANACHRONOS: u32 = 15_381;
const NPC_FANDRAL: u32 = 15_382;
const NPC_ARYGOS: u32 = 15_380;
const NPC_MERITHRA: u32 = 15_378;
const NPC_CAELESTRASZ: u32 = 15_379;
const NPC_QIRAJI_WASP: u32 = 15_414;
const NPC_QIRAJI_TANK: u32 = 15_422;
const NPC_KALDOREI: u32 = 15_423;
const NPC_ANUBISATH: u32 = 15_424;

const EVENT_ANIM_TIMERS: [u32; 68] = [
    2_000, 4_000, 500, 500, 2_000, 8_000, 6_000, 2_000, 2_500, 3_000, 4_000, 4_000, 1_250, 250,
    3_000, 2_000, 3_000, 3_000, 4_000, 4_000, 1_000, 1_000, 5_000, 3_000, 3_000, 3_000, 4_000,
    2_500, 2_000, 250, 25, 3_000, 10_000, 2_000, 8_000, 4_000, 2_000, 5_000, 7_000, 4_000, 2_000,
    4_000, 3_000, 3_000, 3_000, 3_000, 8_000, 1_000, 3_000, 3_000, 3_000, 3_000, 3_000, 3_000,
    3_000, 2_000, 2_000, 4_000, 3_000, 2_000, 3_000, 15_000, 5_000, 3_500, 5_000, 3_500, 5_000, 0,
];

/// Exact 59 `SpawnLocation` `(x, y, z, o)` records (`zone_silithus.cpp:189-261`).
const SPAWN_LOCS: &[f32] = &[
    -8085.0, 1528.0, 2.61, PI, -8080.0, 1526.0, 2.61, PI, -8085.0, 1524.0, 2.61, PI, -8080.0,
    1522.0, 2.61, PI, -8085.0, 1520.0, 2.61, PI, -8085.0, 1524.0, 2.61, PI, -8080.0, 1522.0, 2.61,
    PI, -8085.0, 1520.0, 2.61, PI, -8080.0, 1518.0, 2.61, PI, -8085.0, 1516.0, 2.61, PI, -8085.0,
    1518.0, 2.61, PI, -8080.0, 1516.0, 2.61, PI, -8080.0, 1520.0, 2.61, PI, -8080.0, 1424.0, 2.61,
    PI, -8085.0, 1422.0, 2.61, PI, -8082.0, 1528.0, 2.61, PI, -8078.0, 1525.0, 2.61, PI, -8082.0,
    1524.0, 2.61, PI, -8078.0, 1526.0, 2.61, PI, -8082.0, 1527.0, 2.61, PI, -8082.0, 1524.0, 2.61,
    PI, -8078.0, 1522.0, 2.61, PI, -8082.0, 1520.0, 2.61, PI, -8078.0, 1518.0, 2.61, PI, -8082.0,
    1516.0, 2.61, PI, -8082.0, 1523.0, 2.61, PI, -8078.0, 1521.0, 2.61, PI, -8082.0, 1528.0, 2.61,
    PI, -8078.0, 1519.0, 2.61, PI, -8082.0, 1526.0, 2.61, PI, -8082.0, 1524.0, 2.61, PI, -8078.0,
    1522.0, 2.61, PI, -8082.0, 1520.0, 2.61, PI, -8078.0, 1518.0, 2.61, PI, -8082.0, 1516.0, 2.61,
    PI, -8088.0, 1510.0, 2.61, 0.0, -8084.0, 1520.0, 2.61, 0.0, -8088.0, 1530.0, 2.61, 0.0,
    -8080.0, 1513.0, 2.61, 0.0, -8082.0, 1523.0, 2.61, 0.0, -8085.0, 1518.0, 2.61, 0.0, -8082.0,
    1516.0, 2.61, 0.0, -8085.0, 1520.0, 2.61, 0.0, -8080.0, 1528.0, 2.61, 0.0, -8082.0, 1513.0,
    2.61, 0.0, -8079.0, 1523.0, 2.61, 0.0, -8080.0, 1531.0, 2.61, 0.0, -8079.0, 1516.0, 2.61, 0.0,
    -8082.0, 1520.0, 2.61, 0.0, -8080.0, 1518.0, 2.61, 0.0, -8081.0, 1514.0, 2.61, 0.0, -8081.0,
    1520.0, 2.61, 0.0, -8081.0, 1526.0, 2.61, 0.0, -8081.0, 1512.0, 2.61, 0.0, -8082.0, 1520.0,
    2.61, 0.0, -8081.0, 1528.0, 2.61, 0.0, -8082.0, 1513.0, 2.61, PI, -8082.0, 1520.0, 2.61, PI,
    -8082.0, 1527.0, 2.61, PI,
];

const WAVES_INFO: [(u8, u8, u32); 5] = [
    (30, 0, NPC_KALDOREI),
    (3, 35, NPC_ANUBISATH),
    (12, 38, NPC_QIRAJI_WASP),
    (6, 50, NPC_QIRAJI_TANK),
    (15, 15, NPC_KALDOREI),
];

/// `TrinityCore` `go_crystalline_tear` (`zone_silithus.cpp:963-1030`).
fn go_crystalline_tear(ctx: &mut GoCtx, hook: GH) {
    if hook != GH::OnQuestAccept || ctx.quest_id != QUEST_ETERNAL_BOARD {
        return;
    }
    let Some(p_guid) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
        return;
    };
    let trigger = with_state(ctx.go_guid, |st| {
        let g = st.guid_slots[0];
        if g.is_empty() {
            return None;
        }
        let p = Position::xyz(st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]);
        (!st.has_flag(0) || dist_3d(ctx.position, p) <= 100.0).then_some(g)
    });
    let Some(trig) = trigger else { return };
    let spawns = [
        (NPC_MERITHRA, (-8034.535, 1535.14, 2.61, 0.0)),
        (NPC_CAELESTRASZ, (-8032.767, 1533.148, 2.61, 1.5)),
        (NPC_ARYGOS, (-8034.52, 1537.843, 2.61, 5.7)),
        (NPC_FANDRAL, (-8028.462, 1535.843, 2.61, PI)),
        (NPC_ANACHRONOS, (-8028.75, 1538.795, 2.61, 4.0)),
    ];
    for (entry, coords) in spawns {
        ctx.push_action(Act::SummonCreature {
            summoner: trig,
            entry,
            position: pos4(coords),
            despawn_ms: 220_000,
            summon_type: TempSummonType::TimedOrDeadDespawn as u8,
        });
    }
    with_state(trig, |st| {
        st.guid_slots[0] = p_guid;
        st.set_flag(0, true);
        st.set_flag(1, true);
        st.set_flag(2, false);
        if st.u32_slots[0] == 0 {
            (st.u32_slots[0], st.u32_slots[1]) = (2_000, 1_000);
        }
    });
    ctx.push_action(Act::SetGuidData {
        target: trig,
        id: 1,
        guid: p_guid,
    });
    ctx.push_action(Act::DoAction {
        target: trig,
        action_id: 1,
    });
}

fn trigger_summon_wave(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let mut wave = with_state(me, |st| st.phase);
    let Some(&(count, loc_idx, _)) = WAVES_INFO.get(wave as usize) else {
        return;
    };
    for i in loc_idx..=loc_idx.saturating_add(count) {
        let base = (i as usize) * 4;
        if base + 3 >= SPAWN_LOCS.len() {
            break;
        }
        let Some(&(_, _, cid)) = WAVES_INFO.get(wave as usize) else {
            break;
        };
        let pos = Position::new(
            SPAWN_LOCS[base],
            SPAWN_LOCS[base + 1],
            SPAWN_LOCS[base + 2],
            SPAWN_LOCS[base + 3],
        );
        summon(
            ctx,
            me,
            cid,
            pos,
            24_000,
            TempSummonType::TimedOrDeadDespawn,
        );
        if i >= 30 {
            wave = 1;
        }
        if i >= 33 {
            wave = 2;
        }
        if i >= 45 {
            wave = 3;
        }
        if i >= 51 {
            wave = 4;
        }
    }
    with_state(me, |st| {
        st.phase = wave;
        st.u32_slots[0] = 0;
        st.u32_slots[1] = 0;
    });
}

fn trigger_just_summoned(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(s) = &ctx.actor else { return };
    let (sg, entry) = (
        s.guid,
        if s.entry == 0 {
            s.guid.entry()
        } else {
            s.entry
        },
    );
    let player = with_state(me, |st| st.guid_slots[0]);
    match entry {
        NPC_MERITHRA | NPC_CAELESTRASZ | NPC_ARYGOS => {
            let disp = match entry {
                NPC_MERITHRA => 15_420,
                NPC_CAELESTRASZ => 15_419,
                _ => 15_418,
            };
            set_nflags(ctx, sg, NPCFlags1::NONE.bits());
            set_stand(ctx, sg, UnitStandStateType::Stand);
            ctx.push_action(Act::SetDisplayId {
                target: sg,
                display_id: disp,
            });
            set_faction(ctx, sg, FACTION_FRIENDLY);
        }
        NPC_ANACHRONOS => with_state(sg, |st| (st.guid_slots[0], st.guid_slots[1]) = (player, me)),
        NPC_KALDOREI => {
            ctx.push_action(Act::SetDisplayId {
                target: sg,
                display_id: 15_427 + rng_range(0, 3),
            });
            with_state(sg, |st| (st.guid_slots[0], st.guid_slots[1]) = (me, player));
        }
        NPC_ANUBISATH | NPC_QIRAJI_WASP | NPC_QIRAJI_TANK => {
            with_state(sg, |st| (st.guid_slots[0], st.guid_slots[1]) = (me, player));
        }
        _ => {}
    }
}

fn trigger_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (active, announce, do_wave) = with_state(me, |st| {
        if st.guid_slots[0].is_empty() || !st.has_flag(0) {
            return (false, false, false);
        }
        let (mut ann, mut wv) = (false, false);
        if st.phase < 4 {
            if !st.has_flag(1) && st.u32_slots[1] <= ctx.diff_ms {
                ann = true;
                st.set_flag(1, true);
            } else {
                st.u32_slots[1] = st.u32_slots[1].saturating_sub(ctx.diff_ms);
            }
            if st.u32_slots[0] <= ctx.diff_ms {
                wv = true;
            } else {
                st.u32_slots[0] -= ctx.diff_ms;
            }
        }
        (true, ann, wv)
    });
    if !active {
        return;
    }
    if announce {
        talk(ctx, me, 0, None);
    }
    if do_wave {
        trigger_summon_wave(ctx);
    }
    if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player)
        && dist_3d(ctx.creature.position, p.position) > 65.0
    {
        if p.has_active_quest(QUEST_ETERNAL_BOARD) {
            ctx.push_action(Act::FailQuest {
                player: p.guid,
                quest_id: QUEST_ETERNAL_BOARD,
            });
        }
        with_state(me, |st| st.set_flag(2, true));
    }
    if with_state(me, |st| st.phase == 4 || st.has_flag(2)) {
        ctx.push_action(Act::EnterEvadeMode { target: me });
        with_state(me, |st| st.reset());
    }
}

/// `TrinityCore` `npc_anachronos_quest_trigger` (`zone_silithus.cpp:786-936`).
fn npc_anachronos_quest_trigger(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.reset();
                (st.u32_slots[0], st.u32_slots[1]) = (2_000, 1_000);
            });
            note(ctx, "set_visible", format!("unit={me} visible=false"));
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            if ctx.data_id == 0 {
                link_go_creature(ctx.data_guid, me, ctx.creature.position);
            } else if ctx.data_id == 1 {
                with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
            }
        }
        CH::DoAction => match ctx.action_id {
            1 => with_state(me, |st| {
                st.set_flag(0, true);
                st.set_flag(1, true);
                st.set_flag(2, false);
                if st.u32_slots[0] == 0 {
                    (st.u32_slots[0], st.u32_slots[1]) = (2_000, 1_000);
                }
            }),
            2 => with_state(me, |st| {
                st.i32_slots[0] -= 1;
                if st.i32_slots[0] == 0 {
                    st.set_flag(1, false);
                }
            }),
            3 => {
                ctx.push_action(Act::EnterEvadeMode { target: me });
                with_state(me, |st| st.reset());
            }
            _ => {}
        },
        CH::JustSummoned => trigger_just_summoned(ctx),
        CH::UpdateAi => trigger_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

struct CastGuids {
    me: ObjectGuid,
    player: ObjectGuid,
    fandral: ObjectGuid,
    arygos: ObjectGuid,
    cael: ObjectGuid,
    merithra: ObjectGuid,
    trigger: ObjectGuid,
}

fn vis_off(ctx: &mut Ctx, u: ObjectGuid) {
    note(ctx, "set_visible", format!("unit={u} visible=false"));
}

fn liftoff(ctx: &mut Ctx, u: ObjectGuid, dest: Option<(f32, f32, f32)>) {
    emote(ctx, u, EMOTE_ONESHOT_LIFTOFF);
    note(ctx, "set_disable_gravity", format!("unit={u} on=true"));
    if let Some((x, y, z)) = dest {
        move_point(ctx, u, 0, Position::xyz(x, y, z));
    }
}

fn anachronos_step_a(ctx: &mut Ctx, c: &CastGuids, step: u8) {
    match step {
        0 => talk(ctx, c.me, 0, Some(c.fandral)),
        1 => talk(ctx, c.fandral, 0, Some(c.me)),
        2 => talk(ctx, c.merithra, 3, None),
        3 => talk(ctx, c.merithra, 0, None),
        4 => talk(ctx, c.arygos, 2, None),
        5 => talk(ctx, c.cael, 0, None),
        6 => talk(ctx, c.merithra, 1, None),
        7 => move_point(ctx, c.merithra, 0, Position::xyz(-8065.0, 1530.0, 2.61)),
        8 => talk(ctx, c.merithra, 2, None),
        9 => cast(ctx, c.merithra, c.merithra, 25_105, true),
        10 => liftoff(ctx, c.merithra, Some((-8065.0, 1530.0, 6.61))),
        11 => cast(ctx, c.merithra, c.merithra, 24_818, false),
        12 => move_point(ctx, c.merithra, 0, Position::xyz(-8100.0, 1530.0, 50.0)),
        14 => {
            talk(ctx, c.arygos, 0, None);
            vis_off(ctx, c.merithra);
        }
        15 => {
            move_point(ctx, c.arygos, 0, Position::xyz(-8065.0, 1530.0, 2.61));
            move_point(ctx, c.merithra, 0, Position::xyz(-8034.535, 1535.14, 2.61));
        }
        16 => talk(ctx, c.arygos, 1, None),
        17 => cast(ctx, c.arygos, c.arygos, 25_107, true),
        18 => liftoff(ctx, c.arygos, Some((-8065.0, 1530.0, 6.61))),
        19 => cast(ctx, c.arygos, c.arygos, 50_505, false),
        20 => move_point(ctx, c.arygos, 0, Position::xyz(-8095.0, 1530.0, 50.0)),
        22 => talk(ctx, c.cael, 1, Some(c.fandral)),
        23 => {
            move_point(ctx, c.cael, 0, Position::xyz(-8065.0, 1530.0, 2.61));
            vis_off(ctx, c.arygos);
            move_point(ctx, c.arygos, 0, Position::xyz(-8034.535, 1535.14, 2.61));
        }
        24 => talk(ctx, c.cael, 2, None),
        25 => cast(ctx, c.cael, c.cael, 25_106, true),
        26 => liftoff(ctx, c.cael, Some((-8065.0, 1530.0, 7.61))),
        27 => cast(ctx, c.cael, c.cael, 54_293, false),
        28 => talk(ctx, c.me, 1, Some(c.fandral)),
        29 => {
            move_point(ctx, c.cael, 0, Position::xyz(-8095.0, 1530.0, 50.0));
            talk(ctx, c.fandral, 1, None);
        }
        31 => talk(ctx, c.me, 2, Some(c.fandral)),
        32 => {
            vis_off(ctx, c.cael);
            move_point(ctx, c.cael, 0, Position::xyz(-8034.535, 1535.14, 2.61));
            move_point(ctx, c.fandral, 0, Position::xyz(-8108.0, 1529.0, 2.77));
            move_point(ctx, c.me, 0, Position::xyz(-8113.0, 1525.0, 2.77));
        }
        _ => {}
    }
}

fn anachronos_step_b(ctx: &mut Ctx, c: &CastGuids, step: u8) {
    let gate = Position::new(-8130.0, 1525.0, 17.5, 0.0);
    let spawn_go = |ctx: &mut Ctx, summoner: ObjectGuid, entry: u32| {
        ctx.push_action(Act::SpawnGameObject {
            summoner,
            entry,
            position: gate,
            despawn_secs: 0,
        });
    };
    match step {
        33 => {
            talk(ctx, c.me, 3, None);
            move_point(ctx, c.cael, 0, Position::xyz(-8050.0, 1473.0, 65.0));
        }
        34 => cast(ctx, c.me, c.player, 23_017, true),
        35 => ctx.push_action(Act::cast_spell_at(
            c.me,
            Position::xyz(-8088.0, 1520.43, 2.67),
            25_158,
            true,
        )),
        36 => cast(ctx, c.me, c.player, 25_159, true),
        37 => spawn_go(ctx, c.me, 176_146),
        38 => {
            cast(ctx, c.me, c.player, 25_166, true);
            spawn_go(ctx, c.me, 176_148);
        }
        39 => talk(ctx, c.me, 4, Some(c.fandral)),
        40 => cast(ctx, c.fandral, c.me, 25_167, true),
        41 => {
            spawn_go(ctx, c.fandral, 176_147);
            talk(ctx, c.fandral, 2, None);
        }
        42 => {
            note(ctx, "cast_stop", format!("unit={}", c.me));
            talk(ctx, c.fandral, 6, None);
        }
        43 => note(ctx, "cast_stop", format!("unit={}", c.fandral)),
        44 => talk(ctx, c.me, 5, None),
        45 => talk(ctx, c.me, 6, None),
        46 => {
            talk(ctx, c.me, 7, None);
            move_point(ctx, c.me, 0, Position::xyz(-8110.0, 1527.0, 2.77));
        }
        47 => talk(ctx, c.me, 10, None),
        48 => talk(ctx, c.fandral, 3, Some(c.me)),
        49 => talk(ctx, c.fandral, 4, Some(c.me)),
        _ => {}
    }
}

fn anachronos_step_c(ctx: &mut Ctx, c: &CastGuids, step: u8) {
    match step {
        50 => {
            talk(ctx, c.fandral, 7, None);
            ctx.push_action(Act::cast_spell_at(
                c.fandral,
                Position::xyz(-8127.0, 1525.0, 17.5),
                33_806,
                true,
            ));
        }
        51 => {
            let mobs: Vec<ObjectGuid> = with_state(c.me, |st| {
                st.tracked_guids
                    .iter()
                    .copied()
                    .filter(|g| {
                        matches!(
                            g.entry(),
                            NPC_KALDOREI | NPC_ANUBISATH | NPC_QIRAJI_WASP | NPC_QIRAJI_TANK
                        )
                    })
                    .collect()
            });
            for target in mobs {
                ctx.push_action(Act::DespawnTarget {
                    target,
                    delay_ms: 0,
                });
            }
        }
        52 => {
            move_point(ctx, c.fandral, 0, Position::xyz(-8028.75, 1538.795, 2.61));
            talk(ctx, c.fandral, 8, Some(c.me));
        }
        53 => talk(ctx, c.fandral, 5, None),
        54 => talk(ctx, c.me, 11, None),
        55 => vis_off(ctx, c.fandral),
        56 => {
            talk(ctx, c.me, 12, None);
            move_point(ctx, c.me, 0, Position::xyz(-8116.0, 1522.0, 3.65));
        }
        57 => move_point(ctx, c.me, 0, Position::xyz(-8116.7, 1527.0, 3.7)),
        58 => move_point(ctx, c.me, 0, Position::xyz(-8112.67, 1529.9, 2.86)),
        59 => move_point(ctx, c.me, 0, Position::xyz(-8117.99, 1532.24, 3.94)),
        60 => {
            talk(ctx, c.me, 9, Some(c.player));
            move_point(ctx, c.me, 0, Position::xyz(-8113.46, 1524.16, 2.89));
        }
        61 => {
            move_point(ctx, c.me, 0, Position::xyz(-8057.1, 1470.32, 2.61));
            let near = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == c.player)
                .is_none_or(|p| dist_3d(ctx.creature.position, p.position) <= 15.0);
            if near {
                group_event(ctx, c.player, QUEST_ETERNAL_BOARD);
            }
        }
        62 => ctx.push_action(Act::SetDisplayId {
            target: c.me,
            display_id: 15_500,
        }),
        63 => liftoff(ctx, c.me, None),
        64 => move_point(ctx, c.me, 0, Position::xyz(-8000.0, 1400.0, 150.0)),
        65 => {
            vis_off(ctx, c.me);
            if !c.trigger.is_empty() {
                talk(ctx, c.me, 1, None);
                do_action(ctx, c.trigger, 3);
                with_state(c.me, |st| st.set_flag(0, true));
            }
        }
        _ => {}
    }
}

/// `TrinityCore` `npc_anachronos_the_ancient` (`zone_silithus.cpp:321-650`).
fn npc_anachronos_the_ancient(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => {
            with_state(me, |st| {
                st.reset();
                st.set_flag(1, true);
                st.u32_slots[0] = 1_500;
            });
            set_uflags(ctx, me, UnitFlags::NON_ATTACKABLE);
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => with_state(me, |st| {
            let g = ctx.data_guid;
            if g.is_player() {
                st.guid_slots[0] = g;
            } else if ctx.data_id == 1 {
                st.guid_slots[1] = g;
            } else {
                st.track_guid_once(g);
            }
        }),
        CH::UpdateAi => {
            let ready = with_state(me, |st| {
                if !st.has_flag(1) {
                    st.set_flag(1, true);
                    st.u32_slots[0] = 1_500;
                }
                if st.u32_slots[0] == 0 {
                    return None;
                }
                if st.u32_slots[0] > ctx.diff_ms {
                    st.u32_slots[0] -= ctx.diff_ms;
                    return None;
                }
                let find = |e: u32| {
                    st.tracked_guids
                        .iter()
                        .copied()
                        .find(|g| g.entry() == e)
                        .unwrap_or(ObjectGuid::EMPTY)
                };
                let cg = CastGuids {
                    me,
                    player: st.guid_slots[0],
                    fandral: find(NPC_FANDRAL),
                    arygos: find(NPC_ARYGOS),
                    cael: find(NPC_CAELESTRASZ),
                    merithra: find(NPC_MERITHRA),
                    trigger: st.guid_slots[1],
                };
                if [cg.player, cg.fandral, cg.arygos, cg.cael, cg.merithra]
                    .iter()
                    .any(ObjectGuid::is_empty)
                {
                    return None;
                }
                let step = st.phase;
                st.u32_slots[0] = EVENT_ANIM_TIMERS.get(step as usize).copied().unwrap_or(0);
                let ended = st.has_flag(0);
                st.phase = step.saturating_add(1);
                Some((cg, step, ended))
            });
            if let Some((cg, step, false)) = ready {
                if step <= 32 {
                    anachronos_step_a(ctx, &cg, step);
                } else if step <= 49 {
                    anachronos_step_b(ctx, &cg, step);
                } else {
                    anachronos_step_c(ctx, &cg, step);
                }
            }
            let (cnt, ended) = with_state(me, |st| (st.phase, st.has_flag(0)));
            if cnt < 65 {
                ctx.push_action(Act::CombatStop { target: me });
            }
            if cnt >= 65 || ended {
                ctx.push_action(Act::EnterEvadeMode { target: me });
                if cnt > 65 || ended {
                    with_state(me, |st| {
                        st.reset();
                        st.set_flag(1, true);
                        st.u32_slots[0] = 1_500;
                    });
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Silithus Eternal Board (`3`) world scripts.
pub(super) fn register_kalimdor_5(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, JustAppeared as Ja, JustSummoned as Js, Reset as Rs,
        SetGuidData as Sg, UpdateAi as Ua,
    };
    reg.register_gameobject_script(
        "go_crystalline_tear",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnQuestAccept], go_crystalline_tear),
    );
    reg.register_creature_script(
        "npc_anachronos_quest_trigger",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Sg, Da, Js, Ua, Cr], npc_anachronos_quest_trigger),
    );
    reg.register_creature_script(
        "npc_anachronos_the_ancient",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Sg, Ua, Cr], npc_anachronos_the_ancient),
    );
}
