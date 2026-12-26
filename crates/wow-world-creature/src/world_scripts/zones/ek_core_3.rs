// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Eastern Kingdoms core (`p254-ek-core`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 (part 3 of 3): Isle of Quel'Danas (`1`),
//! Redridge Mountains (`4`), and Undercity (`2`).

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp, cleanup_world_script_state_like_cpp as cleanup_state,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_roll_chance_like_cpp as roll_chance,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::ek_core_1::{
    SUM_CORPSE, SUM_TIMED, find_tracked, near_actor, p_cast, p_despawn, p_emote, p_move, p_note,
    p_npc_flags, p_smooth, p_sound, p_summon, p_talk, p_talk_if, p_walk, pos4, reg_creatures,
    sched, upsert_tracked,
};

const MENU_EXAMINE_REMAINS: u32 = 10_908;
const NPC_THALORIEN: u32 = 37_205;
const NPC_SUNWELL_DEFENDER: u32 = 37_211;
const NPC_MORLEN: u32 = 37_542;
const NPC_ZOMBIE: u32 = 37_538;
const NPC_GHOUL: u32 = 37_539;
const NPC_RAIDER: u32 = 37_541;
const SPELL_BLOOD_PRESENCE: u32 = 50_689;
const SPELL_KILL_CREDIT: u32 = 70_265;
const SPELL_POLYMORPH_VISUAL: u32 = 27_123;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const DEFENDERS_RUN: &[f32] = &[
    11934.78, -7064.424, 33.38046, 11927.9, -7061.303, 32.00986, 11927.81, -7067.289, 31.81058,
    11927.89, -7058.299, 32.13486, 11927.9, -7061.303, 32.00986, 11934.78, -7064.424, 33.38046,
    11920.69, -7061.134, 30.40684, 11920.56, -7067.133, 30.41605, 11920.76, -7058.135, 30.61656,
    11920.5, -7070.132, 30.40836,
];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const THALORIEN_SUMMON_C: [f32; 4] = [11795.32, -7070.476, 26.27511, 5.67232];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const THALORIEN_FIGHT_C: [f32; 4] = [11788.46, -7063.375, 25.79677, 3.054326];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const MORLEN_SUMMON_C: [f32; 4] = [11766.46, -7050.078, 26.19846, 5.637414];

const NPC_BIGEARL: u32 = 43_248;
const SPELL_INVIS_3: u32 = 80_815;
const SPELL_INVIS_4: u32 = 80_816;
const SPELL_INVIS_19: u32 = 82_099;
const NPC_OSLOW: u32 = 341;
const NPC_MATTHEW: u32 = 652;
const BRIDGE_COWORKERS: [u32; 6] = [341, 648, 649, 650, 651, 652];
const BRIDGE_WORKERS: [u32; 5] = [648, 649, 650, 651, 652];
const CITIZEN_EMOTES: [u32; 6] = [4, 15, 22, 25, 53, 274];

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const TOWNHALL_PATH: &[f32] = &[
    -9221.39, -2198.45, 66.34846, -9221.39, -2198.45, 66.34846, -9226.39, -2196.45, 66.34846,
    -9231.64, -2196.45, 65.34846, -9231.39, -2205.45, 66.34846, -9231.64, -2210.45, 66.34846,
    -9244.14, -2211.2, 66.34846, -9255.31, -2211.62, 63.9334,
];

const QUEST_JOURNEY_TO_UNDERCITY: u32 = 9_180;
const SOUND_CREDIT: u32 = 10_896;
const SOUND_AGGRO: u32 = 5_886;
const NPC_HIGHBORNE_LAMENTER: u32 = 21_628;
const NPC_HIGHBORNE_BUNNY: u32 = 21_641;
const NPC_SUNSORROW: u32 = 16_287;
const SPELL_HIGHBORNE_AURA: u32 = 37_090;
const SPELL_SYLVANAS_CAST: u32 = 36_568;
const SPELL_RIBBON_OF_SOULS: u32 = 37_099;
const SPELL_BLACK_ARROW: u32 = 59_712;
const SPELL_FADE: u32 = 20_672;
const SPELL_FADE_BLINK: u32 = 29_211;
const SPELL_MULTI_SHOT: u32 = 59_713;
const SPELL_SHOT: u32 = 59_710;
const SPELL_SUMMON_SKELETON: u32 = 59_711;
const HIGHBORNE_Z: f32 = -61.0;
const HIGHBORNE_Z_NEW: f32 = -55.5;

#[allow(clippy::unreadable_literal)]
const HIGHBORNE_LOCS: &[f32] = &[
    1285.41, 312.47, 0.51, 1286.96, 310.4, 1.0, 1289.66, 309.66, 1.52, 1292.51, 310.5, 1.99,
];

fn tick_slot(st: &mut WorldScriptEntityStateLikeCpp, flag: u8, idx: usize, diff: u32) -> bool {
    if !st.has_flag(flag) {
        return false;
    }
    if st.u32_slots[idx] <= diff {
        st.set_flag(flag, false);
        true
    } else {
        st.u32_slots[idx] -= diff;
        false
    }
}

fn hp_below_pct_damaged(hp: u64, max_hp: u64, dmg: u32, pct: u64) -> bool {
    max_hp != 0
        && hp.saturating_sub(u64::from(dmg)).saturating_mul(100) < max_hp.saturating_mul(pct)
}

fn update_events_ooc(st: &mut WorldScriptEntityStateLikeCpp, diff: u32, combat: bool) -> Vec<u32> {
    if !combat {
        return st.update_events(diff);
    }
    for (_, rem) in &mut st.events {
        *rem = rem.saturating_sub(diff);
    }
    Vec::new()
}

fn def_pos(i: usize) -> Position {
    let b = i * 3;
    Position::xyz(DEFENDERS_RUN[b], DEFENDERS_RUN[b + 1], DEFENDERS_RUN[b + 2])
}

fn thalorien_start(ctx: &mut Ctx) {
    let (me, a) = (ctx.creature.guid, &mut ctx.actions);
    let p = pos4(THALORIEN_SUMMON_C);
    p_npc_flags(a, me, 0);
    p_summon(a, me, NPC_THALORIEN, p, 0, SUM_CORPSE);
    p_note(a, "summon_creature_group", format!("summoner={me} group=1"));
    sched(me, 1, 3_000);
}

fn thalorien_intro(ctx: &mut Ctx, ev: u32, th: ObjectGuid, summons: &[ObjectGuid]) {
    let (me, a) = (ctx.creature.guid, &mut ctx.actions);
    let is_def = |g: &&ObjectGuid| g.entry() == NPC_SUNWELL_DEFENDER;
    match ev {
        1..=4 => {
            p_talk_if(a, th, (ev - 1) as u8, None);
            sched(me, ev + 1, [5_000, 6_000, 7_000, 4_000][(ev - 1) as usize]);
        }
        5 => {
            for &s in summons {
                p_emote(a, s, 66);
            }
            sched(me, 6, 3_000);
        }
        6 => {
            with_state(me, |st| {
                st.schedule_event(7, 3_000);
                st.schedule_event(8, 2_000);
            });
            for (i, &s) in summons.iter().filter(is_def).enumerate() {
                if i < 5 {
                    p_note(a, "set_facing", format!("target={s} orient=5.67232"));
                } else if i < 10 {
                    p_move(a, s, 0, def_pos(i));
                }
            }
        }
        7 => {
            for (i, &s) in summons.iter().filter(is_def).enumerate() {
                if i + 1 < 10 {
                    p_move(a, s, 0, def_pos(i + 1));
                }
            }
        }
        8 => {
            if !th.is_empty() {
                let f = pos4(THALORIEN_FIGHT_C);
                let msg = format!("{th} {:.3} {:.3} {:.3}", f.x, f.y, f.z);
                p_walk(a, th, true);
                p_move(a, th, 0, f);
                p_emote(a, th, 375);
                p_note(a, "set_home_position", msg);
            }
            sched(me, 9, 4_000);
        }
        9 => {
            p_talk_if(a, th, 4, None);
            with_state(me, |st| {
                st.schedule_event(10, 6_000);
                st.schedule_event(11, 9_000);
            });
        }
        10 => p_summon(a, me, NPC_MORLEN, pos4(MORLEN_SUMMON_C), 0, SUM_CORPSE),
        11 => {
            p_talk_if(a, th, 5, None);
            sched(me, 12, 6_000);
        }
        _ => {}
    }
}

fn thalorien_battle_outro(ctx: &mut Ctx, ev: u32, g: [ObjectGuid; 4], summons: &[ObjectGuid]) {
    let ([pl, th, mor, _], me, a) = (g, ctx.creature.guid, &mut ctx.actions);
    let flags = (UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC).bits();
    let engage = |a: &mut Vec<Act>, target: ObjectGuid| {
        a.push(Act::RemoveUnitFlags { target, flags });
        if !th.is_empty() {
            a.push(Act::StartAttack {
                attacker: target,
                victim: th,
            });
        }
    };
    match ev {
        12 => {
            p_talk_if(a, mor, 0, None);
            sched(me, 13, 7_000);
        }
        13..=15 => {
            p_talk_if(a, mor, (ev - 12) as u8, None);
            let msg = format!("summoner={me} group={}", ev - 11);
            p_note(a, "summon_creature_group", msg);
            sched(me, 16, 3_000);
        }
        16 => {
            for &s in summons {
                if s.entry() != NPC_THALORIEN && s.entry() != NPC_MORLEN {
                    engage(a, s);
                }
            }
        }
        17 => {
            p_talk_if(a, mor, 4, None);
            sched(me, 18, 1_000);
        }
        18 if !mor.is_empty() => engage(a, mor),
        19..=22 => {
            if ev == 19 && !th.is_empty() && !pl.is_empty() {
                p_cast(a, th, pl, SPELL_KILL_CREDIT, false);
            } else if ev == 21 && !th.is_empty() {
                p_cast(a, th, th, SPELL_POLYMORPH_VISUAL, false);
            }
            p_talk_if(a, th, (ev - 13) as u8, None);
            sched(me, ev + 1, [5_000, 7_000, 5_000, 6_000][(ev - 19) as usize]);
        }
        23 => {
            if !th.is_empty() {
                let stand_state = UnitStandStateType::Kneel as u8;
                a.push(Act::SetStandState {
                    target: th,
                    stand_state,
                });
                p_despawn(a, th, 5_000);
            }
            p_npc_flags(a, me, NPCFlags1::GOSSIP.bits());
        }
        _ => {}
    }
}

/// C++ `npc_thalorien_dawnseeker` (`zone_isle_of_queldanas.cpp:123-417`).
fn thalorien_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::GossipSelect => {
            ctx.handled = false;
            if ctx.menu_id == MENU_EXAMINE_REMAINS
                && let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player)
            {
                let player = p.guid;
                ctx.push_action(Act::CloseGossipMenu { player });
                thalorien_start(ctx);
                with_state(me, |st| st.guid_slots[0] = player);
            }
        }
        CH::DoAction if ctx.action_id == 1 => thalorien_start(ctx),
        CH::Reset => {
            let a = &mut ctx.actions;
            p_npc_flags(a, me, NPCFlags1::GOSSIP.bits());
            let old = with_state(me, |st| {
                let list = st.tracked_guids.clone();
                st.reset();
                list
            });
            for g in old {
                p_despawn(a, g, 0);
            }
        }
        CH::JustSummoned => {
            let Some(s) = ctx.actor.as_ref() else { return };
            let (sg, se) = (s.guid, s.entry);
            with_state(me, |st| {
                let _ = st.track_guid_once(sg);
                if se == NPC_THALORIEN {
                    st.guid_slots[1] = sg;
                } else if se == NPC_MORLEN {
                    st.guid_slots[2] = sg;
                }
            });
            if se == NPC_MORLEN {
                p_cast(&mut ctx.actions, sg, sg, SPELL_BLOOD_PRESENCE, false);
            }
        }
        CH::SummonedCreatureDespawn => {
            let Some(s) = ctx.actor.as_ref() else { return };
            let (sg, se) = (s.guid, s.entry);
            with_state(me, |st| {
                st.tracked_guids.retain(|&g| g != sg);
                match st.tracked_guids.len() {
                    2 => match se {
                        NPC_ZOMBIE => st.schedule_event(14, 1_000),
                        NPC_GHOUL => st.schedule_event(15, 1_000),
                        NPC_RAIDER => st.schedule_event(17, 1_000),
                        _ => {}
                    },
                    1 if se == NPC_MORLEN => st.schedule_event(19, 2_000),
                    _ => {}
                }
            });
        }
        CH::UpdateAi => {
            let (due, g, sum) = with_state(me, |st| {
                (
                    st.update_events(ctx.diff_ms),
                    st.guid_slots,
                    st.tracked_guids.clone(),
                )
            });
            for ev in due {
                if ev <= 11 {
                    thalorien_intro(ctx, ev, g[1], &sum);
                } else {
                    thalorien_battle_outro(ctx, ev, g, &sum);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn guard_npc_floor_82(ctx: &mut Ctx) {
    if !ctx.actor.as_ref().is_some_and(|a| a.is_player)
        && hp_below_pct_damaged(ctx.creature.health, ctx.creature.max_health, ctx.damage, 82)
    {
        ctx.damage = 0;
    }
}

/// C++ `npc_big_earl` (`zone_redridge_mountains.cpp:92-112`).
fn big_earl_ai(ctx: &mut Ctx, hook: CH) {
    if hook == CH::DamageTaken {
        guard_npc_floor_82(ctx);
    }
}

/// C++ `npc_dumpy_and_keeshan` (`zone_redridge_mountains.cpp:41-86`).
fn keeshan_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.schedule_event(1, 1_000);
        }),
        CH::DamageTaken => guard_npc_floor_82(ctx),
        CH::UpdateAi if !ctx.creature.in_combat => {
            let due = with_state(me, |st| {
                let hit = st.update_events(ctx.diff_ms).contains(&1);
                if hit {
                    st.schedule_event(1, 1_000);
                }
                hit
            });
            if !due {
                return;
            }
            if let Some(e) = near_actor(ctx, 5.0, |a| a.is_creature && a.entry == NPC_BIGEARL) {
                let z3 = e.has_aura(SPELL_INVIS_3) && ctx.creature.has_aura(SPELL_INVIS_3);
                let z4 = e.has_aura(SPELL_INVIS_4) && ctx.creature.has_aura(SPELL_INVIS_4);
                if z3 || z4 {
                    let (attacker, victim) = (me, e.guid);
                    ctx.push_action(Act::StartAttack { attacker, victim });
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn cache_coworker(ctx: &Ctx) {
    if let Some(a) = near_actor(ctx, 5.0, |a| {
        a.is_creature && a.is_alive && BRIDGE_COWORKERS.contains(&a.entry)
    }) {
        with_state(ctx.creature.guid, |st| upsert_tracked(st, a.guid));
    }
}

/// C++ `npc_bridge_worker_alex` (`zone_redridge_mountains.cpp:144-257`).
fn alex_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.reset();
            st.schedule_event(1, 5_000);
            st.schedule_event(2, rng_range(40_000, 50_000));
            st.schedule_event(3, rng_range(22_000, 30_000));
        }),
        CH::MoveInLineOfSight => cache_coworker(ctx),
        CH::SetGuidData if BRIDGE_COWORKERS.contains(&ctx.data_guid.entry()) => {
            with_state(me, |st| upsert_tracked(st, ctx.data_guid));
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| {
                update_events_ooc(st, ctx.diff_ms, ctx.creature.in_combat)
            });
            for ev in due {
                match ev {
                    1 => cache_coworker(ctx),
                    2 => {
                        let g = with_state(me, |st| {
                            st.schedule_event(2, rng_range(40_000, 50_000));
                            find_tracked(st, NPC_OSLOW)
                        });
                        if let Some(g) = g {
                            p_talk(&mut ctx.actions, g, 0, None);
                        }
                    }
                    3 => {
                        let roll = rng_range(0, 3);
                        p_talk(&mut ctx.actions, me, roll as u8, None);
                        with_state(me, |st| {
                            if roll == 1 {
                                st.schedule_event(4, 2_000);
                            } else if roll == 2 {
                                st.schedule_event(5, 4_000);
                            }
                            st.schedule_event(3, rng_range(22_000, 30_000));
                        });
                    }
                    4 => {
                        let list: Vec<_> = with_state(me, |st| {
                            BRIDGE_WORKERS
                                .iter()
                                .filter_map(|&e| find_tracked(st, e))
                                .collect()
                        });
                        for g in list {
                            p_talk(&mut ctx.actions, g, 0, None);
                        }
                    }
                    5 => {
                        p_talk(&mut ctx.actions, me, 4, None);
                        sched(me, 6, 4_000);
                    }
                    6 => {
                        if let Some(g) = with_state(me, |st| find_tracked(st, NPC_MATTHEW)) {
                            p_talk(&mut ctx.actions, g, 1, None);
                        }
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_redridge_citizen` (`zone_redridge_mountains.cpp:299-363`).
fn citizen_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.schedule_event(7, 2_000);
        }),
        CH::UpdateAi => {
            for ev in with_state(me, |st| {
                update_events_ooc(st, ctx.diff_ms, ctx.creature.in_combat)
            }) {
                let a = &mut ctx.actions;
                match ev {
                    7 => {
                        if ctx.creature.has_aura(SPELL_INVIS_3)
                            || ctx.creature.has_aura(SPELL_INVIS_4)
                        {
                            sched(me, 8, rng_range(5_000, 15_000));
                        } else if ctx.creature.has_aura(SPELL_INVIS_19) {
                            sched(me, 9, rng_range(5_000, 30_000));
                        }
                    }
                    8 => {
                        p_emote(a, me, CITIZEN_EMOTES[rng_range(0, 5) as usize]);
                        sched(me, 8, rng_range(10_000, 25_000));
                    }
                    9 => {
                        if roll_chance(3) {
                            p_talk(a, me, 1, None);
                            sched(me, 10, 2_000);
                        } else {
                            if roll_chance(30) {
                                p_talk(a, me, 0, None);
                            }
                            sched(me, 9, rng_range(30_000, 60_000));
                        }
                    }
                    10 => {
                        p_smooth(a, me, TOWNHALL_PATH, true, false);
                        a.push(Act::DespawnSelf { delay_ms: 30_000 });
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn sylvanas_start_lament(ctx: &mut Ctx, invoker: ObjectGuid) {
    let (me, a) = (ctx.creature.guid, &mut ctx.actions);
    p_talk(a, me, 2, None);
    p_sound(a, me, SOUND_CREDIT);
    p_cast(a, me, me, SPELL_SYLVANAS_CAST, false);
    with_state(me, |st| {
        st.guid_slots[1] = invoker;
        st.flag_bits |= 0b11;
        (st.u32_slots[0], st.u32_slots[1]) = (2_000, 10_000);
    });
    for c in HIGHBORNE_LOCS.chunks_exact(3) {
        let p = Position::new(c[0], c[1], HIGHBORNE_Z, c[2]);
        p_summon(a, me, NPC_HIGHBORNE_LAMENTER, p, 160_000, SUM_TIMED);
    }
}

fn sylvanas_tick_lament(ctx: &mut Ctx, has_cast: bool) -> (Vec<u32>, ObjectGuid) {
    let (me, pos, diff) = (ctx.creature.guid, ctx.creature.position, ctx.diff_ms);
    let (due, lt, at, g) = with_state(me, |st| {
        let lt = tick_slot(st, 0, 0, diff);
        if lt {
            if has_cast {
                st.set_flag(0, true);
                st.u32_slots[0] = 2_000;
            } else {
                st.set_flag(1, false);
                (st.guid_slots[0], st.guid_slots[1]) = (ObjectGuid::EMPTY, ObjectGuid::EMPTY);
            }
        }
        let at = st.has_flag(0) && tick_slot(st, 1, 1, diff);
        let c = if ctx.creature.in_combat {
            st.update_events(diff)
        } else {
            Vec::new()
        };
        (c, lt, at, st.guid_slots)
    });
    let amb = near_actor(ctx, 20.0, |a| a.entry == NPC_SUNSORROW).map_or(g[3], |a| a.guid);
    let a = &mut ctx.actions;
    if lt {
        if has_cast {
            p_summon(a, me, NPC_HIGHBORNE_BUNNY, pos, 3_000, SUM_TIMED);
        } else {
            p_talk(a, me, 1, None);
            p_talk(a, me, 0, None);
            p_emote(a, me, 16);
        }
    }
    if at && !g[1].is_empty() {
        p_talk_if(a, amb, 0, Some(g[1]));
    }
    (due, g[2])
}

fn sylvanas_update(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (due, cv) = sylvanas_tick_lament(ctx, ctx.creature.has_aura(SPELL_SYLVANAS_CAST));
    if due.is_empty() {
        return;
    }
    let act = ctx.actor.as_ref().filter(|a| a.entry != NPC_SUNSORROW);
    let victim = act
        .map(|a| a.guid)
        .or_else(|| (!cv.is_empty()).then_some(cv));
    let far_v = act
        .filter(|a| dist_3d(pos, a.position) > 10.0)
        .map(|a| a.guid);
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            1 => {
                p_cast(a, me, me, SPELL_FADE, false);
                p_cast(a, me, me, SPELL_FADE_BLINK, false);
                if let Some(v) = far_v {
                    p_cast(a, me, v, SPELL_MULTI_SHOT, false);
                }
                sched(me, 1, rng_range(30_000, 35_000));
            }
            2 => {
                p_cast(a, me, me, SPELL_SUMMON_SKELETON, false);
                sched(me, 2, rng_range(20_000, 30_000));
            }
            3..=5 => {
                let tbl = [
                    (SPELL_BLACK_ARROW, 15_000, 20_000),
                    (SPELL_SHOT, 8_000, 10_000),
                    (SPELL_MULTI_SHOT, 10_000, 13_000),
                ];
                let (sp, lo, hi) = tbl[(ev - 3) as usize];
                if let Some(v) = victim {
                    p_cast(a, me, v, sp, false);
                }
                sched(me, ev, rng_range(lo, hi));
            }
            _ => {}
        }
    }
}

/// C++ `npc_lady_sylvanas_windrunner` (`zone_undercity.cpp:99-254`).
fn sylvanas_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.flag_bits &= !0b11;
            st.guid_slots[..3].fill(ObjectGuid::EMPTY);
        }),
        CH::JustEngagedWith => {
            p_sound(&mut ctx.actions, me, SOUND_AGGRO);
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            let init = [30_000, 20_000, 15_000, 8_000, 10_000];
            with_state(me, |st| {
                st.guid_slots[2] = v;
                for (i, ms) in init.into_iter().enumerate() {
                    st.schedule_event((i + 1) as u32, ms);
                }
            });
        }
        CH::QuestReward if ctx.quest_id == QUEST_JOURNEY_TO_UNDERCITY => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                sylvanas_start_lament(ctx, p.guid);
            }
        }
        CH::SetGuidData if ctx.data_id == 1 && !ctx.data_guid.is_empty() => {
            sylvanas_start_lament(ctx, ctx.data_guid);
        }
        CH::JustSummoned => {
            let Some(b) = ctx
                .actor
                .as_ref()
                .filter(|a| a.entry == NPC_HIGHBORNE_BUNNY)
            else {
                return;
            };
            let (bg, bp, mz) = (b.guid, b.position, ctx.creature.position.z);
            let (prev, px, py) = with_state(me, |st| {
                let old = (st.guid_slots[0], st.f32_slots[0], st.f32_slots[1]);
                (st.guid_slots[0], st.f32_slots[0], st.f32_slots[1]) = (bg, bp.x, bp.y);
                old
            });
            let a = &mut ctx.actions;
            if !prev.is_empty() {
                p_move(a, prev, 0, Position::new(px, py, mz + 15.0, 0.0));
                p_cast(a, bg, prev, SPELL_RIBBON_OF_SOULS, false);
            }
            let msg = format!("target={bg} enabled=true");
            p_note(a, "set_disable_gravity", msg);
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = near_actor(ctx, 20.0, |a| a.is_creature && a.entry == NPC_SUNSORROW) {
                let g = a.guid;
                with_state(me, |st| st.guid_slots[3] = g);
            }
        }
        CH::UpdateAi => sylvanas_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_highborne_lamenter` (`zone_undercity.cpp:260-319`).
fn lamenter_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => with_state(me, |st| {
            st.flag_bits |= 0b111;
            (st.u32_slots[0], st.u32_slots[1]) = (10_000, 17_500);
        }),
        CH::UpdateAi => {
            let d = ctx.diff_ms;
            let (mv, cs) = with_state(me, |st| {
                if !st.has_flag(0) {
                    st.flag_bits |= 0b111;
                    (st.u32_slots[0], st.u32_slots[1]) = (10_000, 17_500);
                }
                (tick_slot(st, 1, 0, d), tick_slot(st, 2, 1, d))
            });
            let (p, a) = (ctx.creature.position, &mut ctx.actions);
            if mv {
                let dst = Position::new(p.x, p.y, HIGHBORNE_Z_NEW, p.orientation);
                let msg = format!("target={me} enabled=true");
                p_note(a, "set_disable_gravity", msg);
                p_move(a, me, 0, dst);
            }
            if cs {
                p_cast(a, me, me, SPELL_HIGHBORNE_AURA, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Isle of Quel'Danas (`1`), Redridge Mountains (`4`), and Undercity (`2`) scripts.
pub(super) fn register_queldanas_redridge_undercity(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DamageTaken as Dt, DoAction as Da, GossipSelect as Gs,
        JustAppeared as Ja, JustEngagedWith as Je, JustSummoned as Js, MoveInLineOfSight as Los,
        QuestReward as Qr, Reset as Rs, SetGuidData as Sg, SummonedCreatureDespawn as Scd,
        UpdateAi as Ua,
    };
    reg_creatures(
        reg,
        &[
            (
                "npc_thalorien_dawnseeker",
                &[Rs, Gs, Da, Js, Scd, Ua, Cr],
                thalorien_ai,
            ),
            ("npc_big_earl", &[Dt], big_earl_ai),
            ("npc_dumpy_and_keeshan", &[Rs, Dt, Ua, Cr], keeshan_ai),
            ("npc_bridge_worker_alex", &[Rs, Los, Sg, Ua, Cr], alex_ai),
            ("npc_redridge_citizen", &[Rs, Ua, Cr], citizen_ai),
            (
                "npc_lady_sylvanas_windrunner",
                &[Rs, Je, Qr, Sg, Js, Los, Ua, Cr],
                sylvanas_ai,
            ),
            ("npc_highborne_lamenter", &[Ja, Rs, Je, Ua, Cr], lamenter_ai),
        ],
    );
}
