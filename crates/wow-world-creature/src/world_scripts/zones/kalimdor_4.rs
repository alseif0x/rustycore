// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Kalimdor zone `WorldScript` ports from `TrinityCore` 3.4.3 (part 4):
//! - `zone_the_barrens.cpp` (`1`): `npc_wizzlecrank_shredder`
//! - `zone_winterspring.cpp` (`2`): `npc_ranshalla`, `go_elune_fire`
//! - `zone_silithus.cpp` (`1`): `go_wind_stone`

use std::f32::consts::PI;

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    GameObjectScriptHandlerLikeCpp, WorldScriptUnitSnapLikeCpp,
};

use super::kalimdor_1::{
    FACTION_ESCORTEE_A_NEUTRAL_PASSIVE, GOSSIP_ACTION_INFO_DEF, GOSSIP_SENDER_MAIN,
    POINT_MOTION_TYPE, cast, group_event, link_go_creature, move_point, note, pos4, rem_aura,
    resolve_entry_guid, resolve_linked_creature, set_faction, set_stand, start_attack, start_wp,
    summon, talk,
};

// ============================================================================
// 1. zone_the_barrens.cpp: npc_wizzlecrank_shredder
// ============================================================================

const QUEST_ESCAPE: u32 = 863;
const NPC_PILOT_WIZZ: u32 = 3_451;
const NPC_MERCENARY: u32 = 3_282;

fn wizzlecrank_waypoint(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    match ctx.movement_point_id {
        0 => talk(ctx, me, 1, None),
        9 | 18 => {
            let p = with_state(me, |st| st.guid_slots[0]);
            if !p.is_empty() {
                talk(
                    ctx,
                    me,
                    if ctx.movement_point_id == 9 { 2 } else { 3 },
                    Some(p),
                );
            }
        }
        17 => {
            with_state(me, |st| st.set_flag(1, false));
            let ty = TempSummonType::TimedDespawnOutOfCombat;
            summon(
                ctx,
                me,
                NPC_MERCENARY,
                Position::new(1128.489, -3037.611, 92.701, 1.472),
                120_000,
                ty,
            );
            summon(
                ctx,
                me,
                NPC_MERCENARY,
                Position::new(1160.172, -2980.168, 97.313, 3.690),
                120_000,
                ty,
            );
        }
        24 => with_state(me, |st| {
            st.set_flag(0, true);
            if st.u32_slots[0] == 0 {
                st.u32_slots[0] = 1_000;
            }
        }),
        _ => {}
    }
}

fn wizzlecrank_update(ctx: &mut Ctx) {
    if ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        if !st.has_flag(0) {
            return None;
        }
        if st.u32_slots[0] > ctx.diff_ms {
            st.u32_slots[0] -= ctx.diff_ms;
            return None;
        }
        let cnt = st.u32_slots[1];
        st.u32_slots[1] = cnt.saturating_add(1);
        st.u32_slots[0] = 5_000;
        Some((cnt, st.guid_slots[0]))
    });
    match step {
        Some((0, _)) => talk(ctx, me, 4, None),
        Some((1, _)) => talk(ctx, me, 5, None),
        Some((2, _)) => talk(ctx, me, 6, None),
        Some((3, p)) if !p.is_empty() => {
            group_event(ctx, p, QUEST_ESCAPE);
            ctx.push_action(Act::DespawnSelf { delay_ms: 300_000 });
            summon(
                ctx,
                me,
                NPC_PILOT_WIZZ,
                ctx.creature.position,
                180_000,
                TempSummonType::TimedDespawn,
            );
        }
        _ => {}
    }
}

/// `TrinityCore` `npc_wizzlecrank_shredder` (`zone_the_barrens.cpp:390-513`).
fn npc_wizzlecrank_shredder(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => {
            with_state(me, |st| {
                st.reset();
                st.u32_slots[0] = 1_000;
            });
            ctx.push_action(Act::SetReactState {
                target: me,
                react_state: 1,
            });
        }
        CH::QuestAccept if ctx.quest_id == QUEST_ESCAPE => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                with_state(me, |st| {
                    st.reset();
                    st.u32_slots[0] = 1_000;
                    st.guid_slots[0] = p_guid;
                });
                set_faction(ctx, me, 637);
                talk(ctx, me, 0, None);
                start_wp(ctx, me, 27_514);
            }
        }
        CH::WaypointReached => wizzlecrank_waypoint(ctx),
        CH::MovementInform if ctx.movement_type == 2 && matches!(ctx.movement_point_id, 9 | 18) => {
            wizzlecrank_waypoint(ctx);
        }
        CH::JustSummoned => {
            if let Some((s_guid, entry)) = ctx.actor.as_ref().map(|s| {
                let entry = if s.entry == 0 {
                    s.guid.entry()
                } else {
                    s.entry
                };
                (s.guid, entry)
            }) {
                if entry == NPC_PILOT_WIZZ {
                    set_stand(ctx, me, UnitStandStateType::Dead);
                } else if entry == NPC_MERCENARY {
                    let first = with_state(me, |st| {
                        let w = st.has_flag(1);
                        st.set_flag(1, true);
                        !w
                    });
                    if first {
                        talk(ctx, s_guid, 0, None);
                    }
                    start_attack(ctx, s_guid, me);
                }
            }
        }
        CH::UpdateAi => wizzlecrank_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

// ============================================================================
// 2. zone_winterspring.cpp: npc_ranshalla, go_elune_fire
// ============================================================================

const NPC_RANSHALLA: u32 = 10_300;
const NPC_PRIESTESS: u32 = 12_116;
const NPC_VOICE: u32 = 12_152;
const NPC_GUARDIAN: u32 = 12_140;
const GO_ALTAR: u32 = 177_404;
const GO_FIRE: u32 = 177_417;
const GO_GEM: u32 = 177_414;
const GO_LIGHT: u32 = 177_415;
const SPELL_LIGHT_TORCH: u32 = 18_953;
const QUEST_GUARDIANS_ALTAR: u32 = 4_901;

/// Flat `(text_entry, sayer_entry, say_timer_ms)` triples (`zone_winterspring.cpp:209-241`).
const INTRO_DIALOGUE: &[i32] = &[
    4, 10_300, 2_000, 5, 10_300, 3_000, 10_300, 0, 0, 8, -2, 1_000, 9, -1, 4_000, 10, 10_300,
    4_000, 11, 10_300, 4_000, 12, -2, 4_000, 13, -2, 5_000, 177_414, 0, 5_000, 14, -1, 4_000, -1,
    0, 3_000, 15, -1, 5_000, 16, -1, 4_000, 17, -1, 5_000, 18, -1, 8_000, 12_152, 0, 12_000, 20,
    12_152, 5_000, -2, 0, 3_000, 21, -2, 4_000, 22, -2, 6_000, 23, -1, 5_000, 24, -1, 3_000,
    12_140, 0, 2_000, 25, -1, 4_000, 26, -2, 10_000, -3, 0, 6_000, -4, 0, 2_000, 28, 10_300, 0,
];
const WING_LOCS: [(f32, f32, f32, f32); 8] = [
    (5515.98, -4903.43, 846.30, 4.58),
    (5501.94, -4920.20, 848.69, 6.15),
    (5497.35, -4906.49, 850.83, 2.76),
    (5518.38, -4913.47, 845.57, 0.00),
    (5510.36, -4921.17, 846.33, 0.00),
    (5511.31, -4913.82, 847.17, 0.00),
    (5518.51, -4917.56, 845.23, 0.00),
    (5514.40, -4921.16, 845.49, 0.00),
];

fn find_tracked(guids: &[ObjectGuid], entry: u32) -> ObjectGuid {
    guids
        .iter()
        .copied()
        .find(|g| g.entry() == entry)
        .unwrap_or(ObjectGuid::EMPTY)
}

fn ranshalla_channel(ctx: &mut Ctx, is_altar: bool) {
    let me = ctx.creature.guid;
    let slot = with_state(me, |st| {
        if is_altar {
            st.guid_slots[3]
        } else {
            find_tracked(&st.tracked_guids, GO_FIRE)
        }
    });
    let entry = if is_altar { GO_ALTAR } else { GO_FIRE };
    if let Some(go) = resolve_entry_guid(ctx, entry, 10.0, slot) {
        note(ctx, "go_remove_flag", format!("go={go} flag=16"));
        if is_altar {
            with_state(me, |st| st.guid_slots[3] = go);
        }
        link_go_creature(go, me, ctx.creature.position);
    }
    talk(ctx, me, 2, None);
    talk(ctx, me, 29, None);
    with_state(me, |st| st.set_flag(0, true));
    cast(ctx, me, me, SPELL_LIGHT_TORCH, false);
}

fn ranshalla_did_step(ctx: &mut Ctx, entry: i32) {
    let me = ctx.creature.guid;
    let (player, p1, p2, altar, guard, gem) = with_state(me, |st| {
        (
            st.guid_slots[0],
            st.guid_slots[1],
            st.guid_slots[2],
            st.guid_slots[3],
            find_tracked(&st.tracked_guids, NPC_GUARDIAN),
            find_tracked(&st.tracked_guids, GO_GEM),
        )
    });
    match entry {
        10_300 => ranshalla_channel(ctx, true),
        11 => {
            with_state(me, |st| st.set_flag(0, false));
            note(ctx, "escort_resume", format!("creature={me}"));
        }
        13 if !gem.is_empty() => note(ctx, "go_respawn", format!("go={gem} secs=90")),
        14 if !p1.is_empty() => move_point(ctx, p1, 0, pos4(WING_LOCS[6])),
        18 => {
            summon(
                ctx,
                me,
                NPC_GUARDIAN,
                pos4(WING_LOCS[2]),
                0,
                TempSummonType::CorpseDespawn,
            );
            if !altar.is_empty() {
                summon(
                    ctx,
                    me,
                    NPC_VOICE,
                    ctx.creature.position,
                    30_000,
                    TempSummonType::TimedDespawn,
                );
            }
        }
        20 if !p2.is_empty() => {
            talk(ctx, p2, 19, None);
            move_point(ctx, p2, 0, pos4(WING_LOCS[7]));
        }
        24..=26 => {
            let (target, loc) = match entry {
                24 => (guard, 2usize),
                25 => (p1, 0),
                _ => (p2, 1),
            };
            if !target.is_empty() {
                move_point(ctx, target, 0, pos4(WING_LOCS[loc]));
                ctx.push_action(Act::DespawnTarget {
                    target,
                    delay_ms: 4_000,
                });
            }
        }
        -4 if !player.is_empty() => talk(ctx, me, 27, Some(player)),
        28 => {
            if !altar.is_empty() {
                ctx.push_action(Act::SetGoState {
                    go_guid: altar,
                    state: 1,
                });
            }
            set_stand(ctx, me, UnitStandStateType::Kneel);
            if !player.is_empty() {
                group_event(ctx, player, QUEST_GUARDIANS_ALTAR);
                talk(ctx, me, 28, Some(player));
            }
            ctx.push_action(Act::DespawnSelf { delay_ms: 4_000 });
        }
        _ => {}
    }
}

fn ranshalla_step_dlg(ctx: &mut Ctx, start_at: Option<i32>) {
    let me = ctx.creature.guid;
    if let Some(t) = start_at {
        let Some(idx) = (0..INTRO_DIALOGUE.len() / 3).find(|&i| INTRO_DIALOGUE[i * 3] == t) else {
            return;
        };
        with_state(me, |st| st.u32_slots[2] = idx as u32);
    }
    let step = with_state(me, |st| {
        let base = (st.u32_slots[2] as usize).saturating_mul(3);
        if base + 2 >= INTRO_DIALOGUE.len() {
            st.u32_slots[1] = 0;
            return None;
        }
        let (text_entry, sayer, timer) = (
            INTRO_DIALOGUE[base],
            INTRO_DIALOGUE[base + 1],
            INTRO_DIALOGUE[base + 2] as u32,
        );
        st.u32_slots[1] = timer;
        st.u32_slots[2] = st.u32_slots[2].saturating_add(1);
        let spk = match sayer {
            10_300 => me,
            12_152 => find_tracked(&st.tracked_guids, NPC_VOICE),
            -1 => st.guid_slots[1],
            -2 => st.guid_slots[2],
            _ => ObjectGuid::EMPTY,
        };
        Some((text_entry, sayer, spk))
    });
    if let Some((t, sayer, spk)) = step {
        if sayer != 0 && t >= 0 && !spk.is_empty() {
            talk(ctx, spk, t as u8, None);
        }
        ranshalla_did_step(ctx, t);
    }
}

fn ranshalla_waypoint(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    match ctx.movement_point_id {
        3 => talk(ctx, me, 1, None),
        10 | 15 | 20 | 25 | 36 => ranshalla_channel(ctx, false),
        39 => {
            ranshalla_step_dlg(ctx, Some(4));
            with_state(me, |st| st.set_flag(0, true));
        }
        41 => {
            let lights: Vec<ObjectGuid> = with_state(me, |st| {
                st.tracked_guids
                    .iter()
                    .copied()
                    .filter(|g| g.entry() == GO_LIGHT)
                    .collect()
            });
            for go in lights {
                note(ctx, "go_respawn", format!("go={go} secs=115"));
            }
        }
        42 => {
            with_state(me, |st| {
                st.set_flag(0, true);
                st.schedule_event(1, 2_000);
            });
            summon(
                ctx,
                me,
                NPC_PRIESTESS,
                pos4(WING_LOCS[0]),
                0,
                TempSummonType::CorpseDespawn,
            );
            summon(
                ctx,
                me,
                NPC_PRIESTESS,
                pos4(WING_LOCS[1]),
                0,
                TempSummonType::CorpseDespawn,
            );
            talk(ctx, me, 7, None);
        }
        44 => with_state(me, |st| st.set_flag(0, true)),
        _ => {}
    }
}

fn ranshalla_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (dlg, resume, ev) = with_state(me, |st| {
        let tick = |slot: &mut u32| -> bool {
            if *slot == 0 {
                return false;
            }
            if *slot <= ctx.diff_ms {
                *slot = 0;
                true
            } else {
                *slot -= ctx.diff_ms;
                false
            }
        };
        let d = tick(&mut st.u32_slots[1]);
        let r = tick(&mut st.u32_slots[0]);
        if r {
            st.set_flag(0, false);
        }
        (d, r, st.update_events(ctx.diff_ms).contains(&1))
    });
    if dlg {
        ranshalla_step_dlg(ctx, None);
    }
    if resume {
        note(ctx, "escort_resume", format!("creature={me}"));
    }
    if ev {
        ranshalla_step_dlg(ctx, Some(8));
    }
}

/// `TrinityCore` `npc_ranshalla` (`zone_winterspring.cpp:261-562`).
fn npc_ranshalla(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (0, 0, u32::MAX);
            st.clear_events();
        }),
        CH::QuestAccept if ctx.quest_id == QUEST_GUARDIANS_ALTAR => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                with_state(me, |st| {
                    (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (0, 0, u32::MAX);
                    st.guid_slots[0] = p_guid;
                    st.set_flag(0, false);
                });
                talk(ctx, me, 0, None);
                set_faction(ctx, me, FACTION_ESCORTEE_A_NEUTRAL_PASSIVE);
                start_wp(ctx, me, 82_402);
            }
        }
        CH::WaypointReached => ranshalla_waypoint(ctx),
        CH::JustSummoned => {
            if let Some(s) = &ctx.actor {
                let (sg, e) = (
                    s.guid,
                    if s.entry == 0 {
                        s.guid.entry()
                    } else {
                        s.entry
                    },
                );
                if e == NPC_PRIESTESS {
                    let first = with_state(me, |st| {
                        let empty = st.guid_slots[1].is_empty();
                        st.guid_slots[if empty { 1 } else { 2 }] = sg;
                        empty
                    });
                    move_point(
                        ctx,
                        sg,
                        u32::from(!first),
                        pos4(WING_LOCS[if first { 3 } else { 4 }]),
                    );
                } else if e == NPC_GUARDIAN {
                    with_state(me, |st| _ = st.track_guid_once(sg));
                    move_point(ctx, sg, 0, pos4(WING_LOCS[5]));
                } else if e == NPC_VOICE {
                    with_state(me, |st| _ = st.track_guid_once(sg));
                }
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE
                && ctx.movement_point_id == 1
                && ctx.actor.as_ref().is_some_and(|a| a.entry == NPC_PRIESTESS) =>
        {
            ranshalla_step_dlg(ctx, Some(8));
        }
        CH::DoAction if matches!(ctx.action_id, 1 | 2) => {
            rem_aura(ctx, me, SPELL_LIGHT_TORCH);
            note(
                ctx,
                "interrupt_spell",
                format!("unit={me} spell={SPELL_LIGHT_TORCH}"),
            );
            talk(ctx, me, if ctx.action_id == 2 { 6 } else { 3 }, None);
            with_state(me, |st| st.u32_slots[0] = 2_000);
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => with_state(me, |st| {
            if ctx.data_guid.entry() == GO_ALTAR {
                st.guid_slots[3] = ctx.data_guid;
            } else {
                st.track_guid_once(ctx.data_guid);
            }
        }),
        CH::UpdateAi => ranshalla_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// `TrinityCore` `go_elune_fire` (`zone_winterspring.cpp:568-599`).
fn go_elune_fire(ctx: &mut GoCtx, hook: GH) {
    if hook != GH::OnGossipHello {
        return;
    }
    if let Some(r_guid) = resolve_linked_creature(ctx, NPC_RANSHALLA, 10.0) {
        ctx.push_action(Act::DoAction {
            target: r_guid,
            action_id: if ctx.go_entry == GO_ALTAR { 2 } else { 1 },
        });
    }
    let go = ctx.go_guid;
    ctx.push_action(Act::CustomNote {
        tag: "go_set_flag",
        detail: format!("go={go} flag=16"),
    });
    ctx.handled = false;
}

// ============================================================================
// 3. zone_silithus.cpp: go_wind_stone
// ============================================================================

struct WsTier {
    gid: u32,
    min_rank: u8,
    base: u32,
    items: [u32; 4],
    npcs: [u32; 4],
    spells: [u32; 5],
}

const WS_TIERS: [WsTier; 3] = [
    WsTier {
        gid: 6_540,
        min_rank: 1,
        base: GOSSIP_ACTION_INFO_DEF + 1,
        items: [20_416, 20_420, 20_419, 20_418],
        npcs: [15_209, 15_211, 15_307, 15_212],
        spells: [24_745, 24_747, 24_761, 24_759, 24_757],
    },
    WsTier {
        gid: 6_542,
        min_rank: 2,
        base: GOSSIP_ACTION_INFO_DEF + 6,
        items: [20_432, 20_436, 20_435, 20_433],
        npcs: [15_206, 15_207, 15_208, 15_220],
        spells: [24_762, 24_766, 24_773, 24_771, 24_769],
    },
    WsTier {
        gid: 6_543,
        min_rank: 3,
        base: GOSSIP_ACTION_INFO_DEF + 11,
        items: [20_447, 20_450, 20_449, 20_448],
        npcs: [15_203, 15_305, 15_205, 15_204],
        spells: [24_785, 24_787, 24_793, 24_792, 24_791],
    },
];

const fn ws_gossip_id(menu_id: u32, go_entry: u32) -> u32 {
    if menu_id != 0 {
        return menu_id;
    }
    match go_entry {
        180_456 | 180_518 | 180_529 | 180_544 | 180_549 | 180_564 => 6_540,
        180_461 | 180_534 | 180_554 => 6_542,
        180_466 | 180_539 | 180_559 => 6_543,
        _ => 0,
    }
}

fn twilight_rank(p: &WorldScriptUnitSnapLikeCpp) -> u8 {
    match (p.has_aura(24_746), p.has_aura(24_748), p.has_aura(24_782)) {
        (true, true, true) => 3,
        (true, true, false) => 2,
        (true, false, _) => 1,
        _ => 0,
    }
}

fn wind_stone_select(ctx: &mut GoCtx) {
    let Some(p) = ctx.actor.clone().filter(|a| a.is_player) else {
        return;
    };
    ctx.push_action(Act::CloseGossipMenu { player: p.guid });
    if with_state(ctx.go_guid, |st| st.has_flag(0)) {
        ctx.handled = true;
        return;
    }
    let rank = twilight_rank(&p);
    let offset = ctx.gossip_action.wrapping_sub(GOSSIP_ACTION_INFO_DEF + 1);
    if let Some(tier) = WS_TIERS.get((offset / 5) as usize)
        && ((tier.min_rank == 3 && rank == 3) || (tier.min_rank < 3 && rank >= tier.min_rank))
    {
        let sub = (offset % 5) as usize;
        let npc = if sub == 0 {
            tier.npcs[rng_range(0, 3) as usize]
        } else {
            tier.npcs[sub - 1]
        };
        let go = ctx.go_guid;
        with_state(go, |st| st.set_flag(0, true));
        let pos = Position::new(
            ctx.position.x,
            ctx.position.y,
            ctx.position.z,
            p.position.orientation - PI,
        );
        ctx.push_action(Act::SummonCreature {
            summoner: p.guid,
            entry: npc,
            position: pos,
            despawn_ms: 300_000,
            summon_type: TempSummonType::TimedDespawnOutOfCombat as u8,
        });
        ctx.push_action(Act::cast_spell(go, p.guid, tier.spells[sub], false));
        ctx.push_action(Act::DespawnGameObject {
            go_guid: go,
            delay_secs: 1,
        });
    }
    ctx.handled = true;
}

/// `TrinityCore` `go_wind_stone` (`zone_silithus.cpp:1131-1431`).
fn go_wind_stone(ctx: &mut GoCtx, hook: GH) {
    let go = ctx.go_guid;
    match hook {
        GH::OnGossipHello => {
            if with_state(go, |st| st.has_flag(0)) {
                ctx.handled = true;
                return;
            }
            let Some(p) = ctx.actor.clone().filter(|a| a.is_player) else {
                return;
            };
            let (rank, gid) = (twilight_rank(&p), ws_gossip_id(ctx.menu_id, ctx.go_entry));
            if let Some(t) = WS_TIERS.iter().find(|t| t.gid == gid) {
                if (t.min_rank == 3 && rank == 3) || (t.min_rank < 3 && rank >= t.min_rank) {
                    let mut add_opt = |opt: usize| {
                        ctx.push_action(Act::AddGossipItem {
                            player: p.guid,
                            icon: 0,
                            text: format!("menu:{gid}:{opt}"),
                            sender: GOSSIP_SENDER_MAIN,
                            action: t.base + opt as u32,
                        });
                    };
                    add_opt(0);
                    for (i, item) in t.items.into_iter().enumerate() {
                        if p.has_item(item, 1) {
                            add_opt(i + 1);
                        }
                    }
                } else {
                    ctx.push_action(Act::cast_spell(p.guid, p.guid, 24_803, true));
                }
            }
            ctx.push_action(Act::SendGossipMenu {
                player: p.guid,
                text_id: gid,
                sender: go,
            });
            ctx.handled = true;
        }
        GH::OnGossipSelect => wind_stone_select(ctx),
        GH::DoAction | GH::OnGameObjectStateChanged
            if (hook == GH::DoAction && ctx.action_id == 1)
                || (hook == GH::OnGameObjectStateChanged && ctx.go_state == 1) =>
        {
            with_state(go, |st| st.set_flag(0, false));
            ctx.push_action(Act::CustomNote {
                tag: "go_remove_flag",
                detail: format!("go={go} flag=32"),
            });
        }
        _ => {}
    }
}

/// Register The Barrens (`1`), Winterspring (`2`), and Silithus `go_wind_stone` (`1`).
pub(super) fn register_kalimdor_4(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, JustAppeared as Ja, JustSummoned as Js,
        MovementInform as Mi, QuestAccept as Qa, Reset as Rs, SetGuidData as Sg, UpdateAi as Ua,
        WaypointReached as Wr,
    };
    reg.register_creature_script(
        "npc_wizzlecrank_shredder",
        CreatureScriptHandlerLikeCpp::new(
            &[Ja, Rs, Qa, Wr, Mi, Js, Ua, Cr],
            npc_wizzlecrank_shredder,
        ),
    );
    reg.register_creature_script(
        "npc_ranshalla",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Qa, Wr, Js, Mi, Da, Sg, Ua, Cr], npc_ranshalla),
    );
    reg.register_gameobject_script(
        "go_elune_fire",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello], go_elune_fire),
    );
    reg.register_gameobject_script(
        "go_wind_stone",
        GameObjectScriptHandlerLikeCpp::new(
            &[
                GH::OnGossipHello,
                GH::OnGossipSelect,
                GH::DoAction,
                GH::OnGameObjectStateChanged,
            ],
            go_wind_stone,
        ),
    );
}
