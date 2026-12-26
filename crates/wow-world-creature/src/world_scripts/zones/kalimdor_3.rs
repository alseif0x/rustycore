// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Kalimdor zone `WorldScript` ports from `TrinityCore` 3.4.3 (part 3):
//! - `zone_bloodmyst_isle.cpp` (`2`): `npc_sironas`, `npc_demolitionist_legoso`
//! - `zone_silithus.cpp` (`1`): `npc_qiraj_war_spawn`

use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    get_world_script_state_like_cpp as get_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};

use super::kalimdor_1::{
    EMOTE_ONESHOT_CHEER, EMOTE_ONESHOT_EXCLAMATION, EMOTE_ONESHOT_NONE, EMOTE_ONESHOT_POINT,
    SIZE_OF_GRIDS, cast, do_action, emote, face_orient, face_pos, group_event, move_point, note,
    rem_aura, rem_uflags, resolve_entry_guid, resolve_victim, set_stand, start_attack, start_wp,
    talk,
};

// ============================================================================
// 1. zone_bloodmyst_isle.cpp: npc_sironas, npc_demolitionist_legoso
// ============================================================================

const SPELL_BLOODMYST_TESLA: u32 = 31_611;
const SPELL_SIRONAS_CHANNEL: u32 = 31_612;
const NPC_SIRONAS: u32 = 17_678;
const NPC_TESLA_COIL: u32 = 17_979;
const NPC_LEGOSO: u32 = 17_982;
const GO_EXPLOSIVES_1: u32 = 182_088;
const GO_EXPLOSIVES_2: u32 = 182_091;
const QUEST_ENDING_WORLD: u32 = 9_759;
const PATH_ESCORT_LEGOSO: u32 = 143_858;
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const EXPLOSIVES_POS: [[(f32, f32, f32); 5]; 2] = [
    [
        (-1954.946, -10654.714, 110.448),
        (-1956.331, -10654.494, 110.869),
        (-1955.906, -10656.221, 110.791),
        (-1957.294, -10656.000, 111.219),
        (-1954.462, -10656.451, 110.404),
    ],
    [
        (-1915.137, -10583.651, 178.365),
        (-1914.006, -10582.964, 178.471),
        (-1912.717, -10582.398, 178.658),
        (-1915.056, -10582.251, 178.162),
        (-1913.883, -10581.778, 178.346),
    ],
];

fn sironas_channel_action(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let mut coils = with_state(me, |st| st.tracked_guids.clone());
    if let Some(a) = &ctx.actor
        && (a.entry == NPC_TESLA_COIL || a.guid.entry() == NPC_TESLA_COIL)
        && !coils.contains(&a.guid)
    {
        coils.push(a.guid);
    }
    if ctx.action_id == 1 {
        cast(ctx, me, me, SPELL_SIRONAS_CHANNEL, false);
        for c in coils {
            cast(ctx, c, c, SPELL_BLOODMYST_TESLA, false);
        }
    } else if ctx.action_id == 2 {
        rem_aura(ctx, me, SPELL_SIRONAS_CHANNEL);
        note(
            ctx,
            "interrupt_spell",
            format!("unit={me} spell={SPELL_SIRONAS_CHANNEL}"),
        );
        for c in coils {
            rem_aura(ctx, c, SPELL_BLOODMYST_TESLA);
            note(
                ctx,
                "interrupt_spell",
                format!("unit={c} spell={SPELL_BLOODMYST_TESLA}"),
            );
        }
    }
}

/// `TrinityCore` `npc_sironas` (`zone_bloodmyst_isle.cpp:172-279`).
fn npc_sironas(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = ObjectGuid::EMPTY;
            });
            note(
                ctx,
                "set_display_from_model",
                format!("creature={me} model_idx=1"),
            );
        }
        CH::JustEngagedWith => with_state(me, |st| {
            st.clear_events();
            st.guid_slots[0] = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            st.schedule_event(1, 15_000);
            st.schedule_event(2, 10_000);
            st.schedule_event(3, 5_000);
        }),
        CH::JustDied => {
            note(ctx, "set_object_scale", format!("creature={me} scale=1.0"));
            let leg_slot = with_state(me, |st| {
                st.clear_events();
                st.guid_slots[1]
            });
            if let Some(killer) = &ctx.actor
                && let Some(leg) = resolve_entry_guid(ctx, NPC_LEGOSO, SIZE_OF_GRIDS, leg_slot)
            {
                let starter = get_state(leg).map_or(ObjectGuid::EMPTY, |s| s.guid_slots[0]);
                if killer.guid == leg || killer.is_player || killer.guid == starter {
                    do_action(ctx, leg, 1);
                }
            }
        }
        CH::UpdateAi if ctx.creature.in_combat => {
            let (due, fb) = with_state(me, |st| {
                let evs = st.update_events(ctx.diff_ms);
                for &ev in &evs {
                    let (lo, hi) = match ev {
                        1 => (10_000, 12_000),
                        2 => (15_000, 20_000),
                        _ => (20_000, 25_000),
                    };
                    st.schedule_event(ev, rng_range(lo, hi));
                }
                (evs, st.guid_slots[0])
            });
            if let Some(v) = resolve_victim(ctx, fb) {
                for ev in due {
                    let sp = match ev {
                        1 => 10_966,
                        2 => 12_742,
                        _ => 8_282,
                    };
                    cast(ctx, me, v, sp, false);
                }
            }
        }
        CH::DoAction => sironas_channel_action(ctx),
        CH::SetGuidData if !ctx.data_guid.is_empty() => with_state(me, |st| {
            let g = ctx.data_guid;
            if ctx.data_id == NPC_LEGOSO || g.entry() == NPC_LEGOSO {
                st.guid_slots[1] = g;
            } else if ctx.data_id == NPC_TESLA_COIL || g.entry() == NPC_TESLA_COIL {
                st.track_guid_once(g);
            }
        }),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn legoso_combat_step(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, starter, fb) = with_state(me, |st| {
        for (_, rem) in &mut st.events {
            *rem = rem.saturating_sub(ctx.diff_ms);
        }
        if !ctx.creature.in_combat {
            return (Vec::new(), st.guid_slots[0], st.guid_slots[2]);
        }
        let mut fired = Vec::new();
        let mut i = 0;
        while i < st.events.len() {
            if st.events[i].1 == 0 {
                fired.push(st.events.remove(i).0);
            } else {
                i += 1;
            }
        }
        (fired, st.guid_slots[0], st.guid_slots[2])
    });
    let victim = ctx
        .actor
        .as_ref()
        .filter(|a| a.guid != starter)
        .map(|a| a.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| (!fb.is_empty()).then_some(fb));
    for ev in due {
        match ev {
            1 | 3 | 4 => {
                if ev == 1 {
                    if let Some(v) = victim {
                        cast(ctx, me, v, 8_056, false);
                    }
                } else {
                    cast(ctx, me, me, if ev == 3 { 38_116 } else { 31_633 }, false);
                }
                let cd = if ev == 1 {
                    rng_range(10_000, 15_000)
                } else {
                    rng_range(110_000, 130_000)
                };
                with_state(me, |st| {
                    for (_, rem) in &mut st.events {
                        *rem = rem.saturating_add(1_000);
                    }
                    st.schedule_event(ev, cd);
                });
            }
            2 => {
                let target = if ctx.creature.health_pct() < 85.0 {
                    Some(me)
                } else {
                    ctx.actor
                        .as_ref()
                        .filter(|a| a.guid == starter && a.health_pct() < 85.0)
                        .map(|a| a.guid)
                };
                if let Some(t) = target {
                    cast(ctx, me, t, 8_004, false);
                    with_state(me, |st| st.schedule_event(2, 10_000));
                } else {
                    with_state(me, |st| st.schedule_event(2, 2_000));
                }
            }
            _ => {}
        }
    }
}

fn legoso_spawn_bombs(ctx: &mut Ctx, idx: usize, entry: u32) {
    let me = ctx.creature.guid;
    with_state(me, |st| st.clear_tracked_guids());
    for &(x, y, z) in &EXPLOSIVES_POS[idx] {
        ctx.push_action(Act::SpawnGameObject {
            summoner: me,
            entry,
            position: Position::xyz(x, y, z),
            despawn_secs: 0,
        });
    }
}

fn legoso_despawn_bombs(ctx: &mut Ctx) {
    for go_guid in with_state(ctx.creature.guid, |st| {
        std::mem::take(&mut st.tracked_guids)
    }) {
        ctx.push_action(Act::DespawnGameObject {
            go_guid,
            delay_secs: 0,
        });
    }
}

fn legoso_phase_a(ctx: &mut Ctx, phase: i32) -> Option<(i32, u32)> {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let simple = match phase {
        5 => Some((3u8, 6, 17_500u32)),
        7..=9 => Some(((phase - 2) as u8, phase + 1, 1_000)),
        11 => Some((8, 12, 4_000)),
        14 => Some((9, 15, 4_000)),
        15 => Some((10, -1, 4_000)),
        16 => Some((11, 17, 4_000)),
        18 => Some((12, -1, 7_000)),
        _ => None,
    };
    if let Some((txt, np, tm)) = simple {
        talk(ctx, me, txt, None);
        return Some((np, tm));
    }
    match phase {
        -1 => {
            with_state(me, |st| st.set_flag(1, false));
            note(ctx, "escort_resume", format!("creature={me}"));
            Some((0, 0))
        }
        1 => {
            move_point(ctx, me, 26, Position::xyz(-2021.77, -10_648.8, 129.903));
            Some((-1, 2_000))
        }
        2 => {
            move_point(ctx, me, 22, Position::xyz(-1958.026, -10_660.465, 111.547));
            talk(ctx, me, 2, None);
            Some((3, 2_000))
        }
        3 => {
            set_stand(ctx, me, UnitStandStateType::Kneel);
            Some((4, 10_000))
        }
        4 => {
            set_stand(ctx, me, UnitStandStateType::Stand);
            Some((5, 500))
        }
        6 => {
            legoso_spawn_bombs(ctx, 0, GO_EXPLOSIVES_1);
            emote(ctx, me, EMOTE_ONESHOT_NONE);
            move_point(ctx, me, 23, Position::xyz(-1955.6, -10_669.8, 110.65));
            talk(ctx, me, 4, None);
            Some((-1, 1_500))
        }
        10 => {
            legoso_despawn_bombs(ctx);
            emote(ctx, me, EMOTE_ONESHOT_CHEER);
            Some((11, 2_000))
        }
        12 => {
            face_orient(ctx, me, pos, 2.272);
            Some((13, 1_000))
        }
        13 => {
            emote(ctx, me, EMOTE_ONESHOT_POINT);
            Some((-1, 2_000))
        }
        17 => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                face_pos(ctx, me, pos, p.position);
            }
            Some((18, 1_000))
        }
        _ => None,
    }
}

fn legoso_phase_b(
    ctx: &mut Ctx,
    phase: i32,
    starter: ObjectGuid,
    sironas: Option<ObjectGuid>,
) -> Option<(i32, u32)> {
    let me = ctx.creature.guid;
    match phase {
        19 => {
            set_stand(ctx, me, UnitStandStateType::Kneel);
            Some((20, 11_000))
        }
        20 => {
            talk(ctx, me, 13, None);
            Some((21, 13_000))
        }
        21 => {
            set_stand(ctx, me, UnitStandStateType::Stand);
            Some((22, 1_000))
        }
        22 => {
            legoso_spawn_bombs(ctx, 1, GO_EXPLOSIVES_2);
            talk(ctx, me, 14, None);
            Some((23, 1_000))
        }
        23 => Some((-1, 1_000)),
        24..=26 => {
            talk(ctx, me, (phase - 9) as u8, None);
            Some((phase + 1, 1_000))
        }
        27 => {
            legoso_despawn_bombs(ctx);
            if let Some(s) = sironas {
                rem_uflags(ctx, s, UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC);
            }
            Some((28, 1_000))
        }
        28 => {
            if let Some(s) = sironas {
                do_action(ctx, s, 2);
            }
            Some((29, 1_000))
        }
        29 => {
            if let Some(s) = sironas {
                talk(ctx, s, 0, None);
            }
            Some((30, 1_000))
        }
        30 => {
            if let Some(s) = sironas {
                note(ctx, "set_object_scale", format!("creature={s} scale=3.0"));
            }
            talk(ctx, me, 18, None);
            Some((31, 1_000))
        }
        31 => {
            if let Some(s) = sironas {
                start_attack(ctx, s, if starter.is_empty() { me } else { starter });
            }
            Some((-1, 10_000))
        }
        32 => {
            talk(ctx, me, 19, None);
            Some((33, 2_000))
        }
        33 => {
            emote(ctx, me, EMOTE_ONESHOT_EXCLAMATION);
            Some((34, 2_000))
        }
        34 => {
            if !starter.is_empty() {
                group_event(ctx, starter, QUEST_ENDING_WORLD);
            }
            emote(ctx, me, EMOTE_ONESHOT_CHEER);
            Some((35, 5_000))
        }
        35 => {
            talk(ctx, me, 20, None);
            Some((-1, 30_000))
        }
        _ => None,
    }
}

fn legoso_waypoint(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (starter, sironas_slot) = with_state(me, |st| (st.guid_slots[0], st.guid_slots[1]));
    if starter.is_empty() {
        return;
    }
    let next = match ctx.movement_point_id {
        1 => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                face_pos(ctx, me, pos, p.position);
            }
            talk(ctx, me, 0, None);
            Some((-1, 2_500))
        }
        21 => {
            talk(ctx, me, 1, None);
            Some((2, 8_000))
        }
        22 => {
            face_orient(ctx, me, pos, 1.46);
            None
        }
        24 => {
            face_orient(ctx, me, pos, 1.05);
            Some((7, 1_000))
        }
        25 => Some((1, 500)),
        33 => {
            if let Some(s) = resolve_entry_guid(ctx, NPC_SIRONAS, SIZE_OF_GRIDS, sironas_slot) {
                if let Some((alive, a_pos)) = ctx
                    .actor
                    .as_ref()
                    .filter(|a| a.guid == s)
                    .map(|a| (a.is_alive, a.position))
                {
                    if !alive {
                        note(ctx, "respawn_creature", format!("creature={s}"));
                    }
                    face_pos(ctx, me, pos, a_pos);
                }
                do_action(ctx, s, 1);
            }
            Some((14, 1_000))
        }
        35 => Some((16, 200)),
        39 => Some((19, 500)),
        40 => {
            face_orient(ctx, me, pos, 5.7);
            Some((24, 2_000))
        }
        _ => None,
    };
    if let Some((phase, timer)) = next {
        with_state(me, |st| {
            st.set_flag(1, true);
            st.i32_slots[0] = phase;
            st.u32_slots[0] = timer;
        });
    }
}

/// `TrinityCore` `npc_demolitionist_legoso` (`zone_bloodmyst_isle.cpp:287-744`).
fn npc_demolitionist_legoso(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            note(
                ctx,
                "set_can_dual_wield",
                format!("creature={me} allow=true"),
            );
            with_state(me, |st| {
                st.i32_slots[0] = 0;
                st.u32_slots[0] = 0;
                st.set_flag(0, false);
                st.set_flag(1, false);
                st.clear_events();
                for (ev, ms) in [(1, 1_000), (2, 5_000), (3, 15_000), (4, 20_000)] {
                    st.schedule_event(ev, ms);
                }
            });
        }
        CH::JustEngagedWith => {
            if let Some(v) = ctx.actor.as_ref().map(|a| a.guid) {
                with_state(me, |st| st.guid_slots[2] = v);
            }
        }
        CH::QuestAccept if ctx.quest_id == QUEST_ENDING_WORLD => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                with_state(me, |st| {
                    st.guid_slots[0] = p_guid;
                    st.set_flag(0, true);
                    st.set_flag(1, false);
                });
                start_wp(ctx, me, PATH_ESCORT_LEGOSO);
            }
        }
        CH::WaypointReached => legoso_waypoint(ctx),
        CH::DoAction if ctx.action_id == 1 => with_state(me, |st| {
            st.i32_slots[0] = 32;
            st.u32_slots[0] = 5_000;
        }),
        CH::SetGuidData if !ctx.data_guid.is_empty() => with_state(me, |st| {
            let g = ctx.data_guid;
            if ctx.data_id == 0 && g.is_player() {
                st.guid_slots[0] = g;
            } else if ctx.data_id == NPC_SIRONAS || g.entry() == NPC_SIRONAS {
                st.guid_slots[1] = g;
            } else if matches!(g.entry(), GO_EXPLOSIVES_1 | GO_EXPLOSIVES_2) {
                st.track_guid_once(g);
            }
        }),
        CH::UpdateAi => {
            legoso_combat_step(ctx);
            let step = with_state(me, |st| {
                if !st.has_flag(0) || st.i32_slots[0] == 0 {
                    return None;
                }
                if st.u32_slots[0] <= ctx.diff_ms {
                    Some((st.i32_slots[0], st.guid_slots[0], st.guid_slots[1]))
                } else {
                    if !ctx.creature.in_combat {
                        st.u32_slots[0] -= ctx.diff_ms;
                    }
                    None
                }
            });
            if let Some((phase, starter, s_slot)) = step {
                let sironas = resolve_entry_guid(ctx, NPC_SIRONAS, SIZE_OF_GRIDS, s_slot);
                let next = legoso_phase_a(ctx, phase)
                    .or_else(|| legoso_phase_b(ctx, phase, starter, sironas));
                if let Some((np, nt)) = next {
                    with_state(me, |st| {
                        st.i32_slots[0] = np;
                        st.u32_slots[0] = nt;
                    });
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

// ============================================================================
// 2. zone_silithus.cpp: npc_qiraj_war_spawn
// ============================================================================

const NPC_CAELESTRASZ: u32 = 15_379;
const NPC_QIRAJI_WASP: u32 = 15_414;
const NPC_QIRAJI_TANK: u32 = 15_422;
const NPC_KALDOREI: u32 = 15_423;
const NPC_ANUBISATH: u32 = 15_424;

fn war_spawn_update(ctx: &mut Ctx) {
    let (me, entry) = (ctx.creature.guid, ctx.creature.entry);
    let qiraji = matches!(entry, NPC_ANUBISATH | NPC_QIRAJI_TANK | NPC_QIRAJI_WASP);
    let war = qiraji || entry == NPC_KALDOREI;
    let (casts, visual, need_target, cael_near) = with_state(me, |st| {
        if !st.has_flag(0) {
            st.set_flag(0, true);
            if qiraji {
                st.u32_slots[..3].copy_from_slice(&[38_500, 58_000, 80_950]);
            }
            if war {
                st.u32_slots[3] = 100_000;
            }
        }
        let mut sps = Vec::new();
        if qiraji {
            for (i, sp) in [(0usize, 28_528u32), (1, 35_871), (2, 42_075)] {
                if st.u32_slots[i] <= ctx.diff_ms {
                    sps.push(sp);
                    if i == 0 {
                        sps.push(24_319);
                    }
                    st.u32_slots[i] = 300_000;
                } else {
                    st.u32_slots[i] -= ctx.diff_ms;
                }
            }
        }
        let vis = if war && st.u32_slots[3] <= ctx.diff_ms {
            st.u32_slots[3] = 2_000;
            true
        } else {
            if war {
                st.u32_slots[3] -= ctx.diff_ms;
            }
            false
        };
        let need_t = !st.has_flag(1);
        st.set_flag(1, ctx.creature.in_combat);
        (sps, vis, need_t, st.has_flag(2))
    });
    for sp in casts {
        cast(ctx, me, me, sp, false);
    }
    if visual {
        ctx.push_action(Act::CombatStop { target: me });
        cast(ctx, me, me, 15_533, false);
    }
    if need_target
        && let Some(a) = &ctx.actor
        && a.is_alive
        && dist_3d(ctx.creature.position, a.position) <= 20.0
    {
        let want = if qiraji {
            NPC_KALDOREI
        } else {
            [NPC_QIRAJI_TANK, NPC_ANUBISATH, NPC_QIRAJI_WASP][rng_range(0, 2) as usize]
        };
        if a.entry == want || a.guid.entry() == want {
            start_attack(ctx, me, a.guid);
            with_state(me, |st| st.set_flag(1, true));
        }
    }
    let actor_cael = ctx.actor.as_ref().is_some_and(|a| {
        a.entry == NPC_CAELESTRASZ && dist_3d(ctx.creature.position, a.position) <= 60.0
    });
    if !cael_near && !actor_cael {
        cast(ctx, me, me, 33_652, false);
    }
}

/// `TrinityCore` `npc_qiraj_war_spawn` (`zone_silithus.cpp:663-780, 938-949`).
fn npc_qiraj_war_spawn(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.reset()),
        CH::JustDied => {
            ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
            let trig = with_state(me, |st| st.guid_slots[0]);
            if !trig.is_empty() {
                do_action(ctx, trig, 2);
            }
            let _ = cleanup_state(me);
        }
        CH::SetData if ctx.data_id == 1 => with_state(me, |st| st.set_flag(2, ctx.data_value != 0)),
        CH::SetGuidData if !ctx.data_guid.is_empty() => with_state(me, |st| {
            st.guid_slots[usize::from(ctx.data_id != 0)] = ctx.data_guid;
        }),
        CH::UpdateAi => war_spawn_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Bloodmyst Isle (`2`) and Silithus `npc_qiraj_war_spawn` (`1`).
pub(super) fn register_kalimdor_3(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, JustDied as Jd, JustEngagedWith as Je,
        QuestAccept as Qa, Reset as Rs, SetData as Sd, SetGuidData as Sg, UpdateAi as Ua,
        WaypointReached as Wr,
    };
    let mut add = |n: &'static str, h: &[CH], f: fn(&mut Ctx, CH)| {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    };
    add("npc_sironas", &[Rs, Je, Jd, Ua, Da, Sg, Cr], npc_sironas);
    add(
        "npc_demolitionist_legoso",
        &[Rs, Je, Qa, Wr, Da, Sg, Ua, Cr],
        npc_demolitionist_legoso,
    );
    add(
        "npc_qiraj_war_spawn",
        &[Rs, Jd, Sd, Sg, Ua, Cr],
        npc_qiraj_war_spawn,
    );
}
