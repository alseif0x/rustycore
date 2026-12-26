// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Eastern Kingdoms core (`p254-ek-core`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 (part 1 of 3): Scarlet Enclave (`1`), Blasted Lands (`1`),
//! Dun Morogh (`1`), Coldridge Valley (`3`), Duskwood boss (`1`), plus
//! `SCRIPT_NAMES_EK_CORE` (`24`) and `register_ek_core`.

use wow_constants::object::TempSummonType;
use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp, cleanup_world_script_state_like_cpp as cleanup_state,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    PlayerHookKindLikeCpp as PH, PlayerScriptCtxLikeCpp, PlayerScriptHandlerLikeCpp,
    WorldScriptUnitSnapLikeCpp as Snap,
};

/// Exact set of all `24` non-spell Eastern Kingdoms core `ScriptName`s across
/// `11` `TrinityCore` 3.4.3 files (excluding `zone_silverpine_forest.cpp`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_EK_CORE: &[&str] = &[
    "npc_valkyr_battle_maiden",
    "player_teleport_to_tanaan",
    "npc_frozen_mountaineer",
    "npc_wounded_coldridge_mountaineer",
    "npc_wounded_milita",
    "npc_milos_gyro",
    "boss_twilight_corrupter",
    "at_twilight_grove",
    "npc_cameron",
    "npc_master_mathias_shaw_human_heritage_lions_pride_inn_basement",
    "npc_vanessa_vancleef_human_heritage_lions_pride_inn_basement",
    "conversation_an_unlikely_informant",
    "conversation_the_new_classington_estate",
    "at_human_heritage_lions_pride_inn_basement_enter",
    "npc_partygoer_pather",
    "npc_partygoer",
    "npc_sharpbeak",
    "npc_thalorien_dawnseeker",
    "npc_big_earl",
    "npc_dumpy_and_keeshan",
    "npc_bridge_worker_alex",
    "npc_redridge_citizen",
    "npc_lady_sylvanas_windrunner",
    "npc_highborne_lamenter",
];

pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const EFFECT_MOTION_TYPE: u32 = 16;
pub(super) const POINT_ID_FACING: u32 = u32::MAX;
pub(super) const SUM_TIMED: u8 = TempSummonType::TimedDespawn as u8;
pub(super) const SUM_CORPSE: u8 = TempSummonType::CorpseDespawn as u8;
pub(super) const SUM_MANUAL: u8 = TempSummonType::ManualDespawn as u8;

const SPELL_REVIVE: u32 = 51_918;
const SPELL_TELEPORT_TO_TANAAN: u32 = 167_771;
const MOVIE_INTO_THE_PORTAL: u32 = 185;
const SPELL_SUMMON_FROZEN_TOMB: u32 = 77_906;
const SPELL_FREEZE_ANIM: u32 = 77_910;
const NPC_JOREN_IRONSTOCK: u32 = 37_081;
const SPELL_HEAL_WOUNDED_MOUNTAINEER: u32 = 69_855;
const SPELL_LOW_HEALTH: u32 = 76_143;
const QUEST_KILL_CREDIT_MILITA: u32 = 44_175;
const SPELL_FLASH_HEAL: u32 = 2_061;
const NPC_MILO: u32 = 37_518;
const SPELL_RIDE_VEHICLE: u32 = 46_598;
pub(super) const NPC_TWILIGHT_CORRUPTER: u32 = 15_625;
const SPELL_SOUL_CORRUPTION: u32 = 25_805;
const SPELL_CREATURE_OF_NIGHTMARE: u32 = 25_806;
const SPELL_LEVEL_UP: u32 = 24_312;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const KHARANOS_PATH: &[f32] = &[
    -6247.328, 299.5365, 390.266, -6247.328, 299.5365, 390.266, -6250.934, 283.5417, 393.46,
    -6253.335, 252.7066, 403.0702, -6257.292, 217.4167, 424.3807, -6224.2, 159.9861, 447.0882,
    -6133.597, 164.3177, 491.0316, -6084.236, 183.375, 508.5401, -6020.382, 179.5052, 521.5396,
    -5973.592, 161.7396, 521.5396, -5953.665, 151.6111, 514.5687, -5911.031, 146.4462, 482.1806,
    -5886.389, 124.125, 445.6252, -5852.08, 55.80903, 406.7922, -5880.707, 12.59028, 406.7922,
    -5927.887, -74.02257, 406.7922, -5988.436, -152.0174, 425.6251, -6015.274, -279.467, 449.528,
    -5936.465, -454.1875, 449.528, -5862.575, -468.0504, 444.3899, -5783.58, -458.6042, 432.5026,
    -5652.707, -463.4427, 415.0308, -5603.897, -466.3438, 409.8931, -5566.957, -472.5642, 399.0056,
];

pub(super) fn sched(me: ObjectGuid, ev: u32, ms: u32) {
    with_state(me, |st| st.schedule_event(ev, ms));
}

pub(super) fn pos4(c: [f32; 4]) -> Position {
    Position::new(c[0], c[1], c[2], c[3])
}

pub(super) fn p_cast(a: &mut Vec<Act>, c: ObjectGuid, t: ObjectGuid, sp: u32, trig: bool) {
    a.push(Act::cast_spell(c, t, sp, trig));
}

pub(super) fn p_talk(a: &mut Vec<Act>, spk: ObjectGuid, id: u8, target: Option<ObjectGuid>) {
    a.push(Act::Talk {
        speaker: spk,
        text_id: id,
        target,
    });
}

pub(super) fn p_talk_if(a: &mut Vec<Act>, spk: ObjectGuid, id: u8, target: Option<ObjectGuid>) {
    if !spk.is_empty() {
        p_talk(a, spk, id, target);
    }
}

pub(super) fn p_emote(a: &mut Vec<Act>, target: ObjectGuid, emote_id: u32) {
    a.push(Act::Emote { target, emote_id });
}

pub(super) fn p_move(a: &mut Vec<Act>, target: ObjectGuid, point_id: u32, destination: Position) {
    a.push(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn p_note(a: &mut Vec<Act>, tag: &'static str, detail: String) {
    a.push(Act::CustomNote { tag, detail });
}

pub(super) fn p_walk(a: &mut Vec<Act>, target: ObjectGuid, walk: bool) {
    a.push(Act::SetWalk { target, walk });
}

pub(super) fn p_npc_flags(a: &mut Vec<Act>, target: ObjectGuid, flags: u32) {
    a.push(Act::SetNpcFlags { target, flags });
}

pub(super) fn p_wp(a: &mut Vec<Act>, target: ObjectGuid, path_id: u32) {
    a.push(Act::StartWaypoint {
        target,
        path_id,
        repeat: false,
    });
}

pub(super) fn p_despawn(a: &mut Vec<Act>, target: ObjectGuid, delay_ms: u32) {
    a.push(Act::DespawnTarget { target, delay_ms });
}

pub(super) fn p_sound(a: &mut Vec<Act>, source: ObjectGuid, sound_id: u32) {
    a.push(Act::PlaySound {
        source,
        sound_id,
        target_player: None,
    });
}

pub(super) fn p_summon(a: &mut Vec<Act>, s: ObjectGuid, e: u32, p: Position, ms: u32, st: u8) {
    a.push(Act::SummonCreature {
        summoner: s,
        entry: e,
        position: p,
        despawn_ms: ms,
        summon_type: st,
    });
}

pub(super) fn p_smooth(a: &mut Vec<Act>, target: ObjectGuid, flat: &[f32], walk: bool, fly: bool) {
    let (n, b) = ((flat.len() / 3) as u32, flat.len().saturating_sub(3));
    let dst = Position::xyz(flat[b], flat[b + 1], flat[b + 2]);
    let msg = format!("id={n} points={n} walk={walk} fly={fly}");
    p_move(a, target, n, dst);
    p_note(a, "move_smooth_path", msg);
}

pub(super) fn pos_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn near_actor(ctx: &Ctx, max_d: f32, f: impl Fn(&Snap) -> bool) -> Option<&Snap> {
    let p = ctx.creature.position;
    ctx.actor
        .as_ref()
        .filter(|a| f(a) && dist_3d(p, a.position) <= max_d)
}

pub(super) fn upsert_tracked(st: &mut WorldScriptEntityStateLikeCpp, guid: ObjectGuid) {
    let e = guid.entry();
    if let Some(s) = st.tracked_guids.iter_mut().find(|g| g.entry() == e) {
        *s = guid;
    } else {
        st.tracked_guids.push(guid);
    }
}

pub(super) fn find_tracked(st: &WorldScriptEntityStateLikeCpp, entry: u32) -> Option<ObjectGuid> {
    st.tracked_guids
        .iter()
        .copied()
        .find(|g| g.entry() == entry)
}

pub(super) fn reg_creatures(
    reg: &mut WorldScriptRegistryLikeCpp,
    list: &[(&'static str, &[CH], fn(&mut Ctx, CH))],
) {
    for &(n, h, f) in list {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    }
}

fn valkyr_init(st: &mut WorldScriptEntityStateLikeCpp) {
    if !st.has_flag(0) {
        st.set_flag(0, true);
        (st.u32_slots[0], st.phase) = (500, 0);
    }
}

fn valkyr_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let ap = ctx.actor.as_ref().filter(|a| a.is_player);
    let op = ctx.creature.owner_guid.filter(ObjectGuid::is_player);
    let step = with_state(me, |st| {
        valkyr_init(st);
        if st.u32_slots[0] > ctx.diff_ms {
            st.u32_slots[0] -= ctx.diff_ms;
            return None;
        }
        let g0 = st.guid_slots[0];
        let pg = ap
            .map(|a| a.guid)
            .or(op)
            .or_else(|| g0.is_player().then_some(g0));
        if pg.is_none() && st.phase < 3 {
            st.phase = 3;
        }
        let cur = st.phase;
        let f = st.f32_slots;
        let saved = st.has_flag(1).then(|| Position::xyz(f[0], f[1], f[2]));
        let res_req = st.has_flag(2) || ap.is_some_and(|p| p.has_aura(SPELL_REVIVE));
        st.u32_slots[0] = [500, 4_500, 5_000, 3_000]
            .get(cur as usize)
            .copied()
            .unwrap_or(0);
        st.phase = cur.saturating_add(1);
        Some((cur, pg, saved, res_req))
    });
    let Some((phase, player_guid, saved_pos, res_req)) = step else {
        return;
    };
    let a = &mut ctx.actions;
    match phase {
        0 => {
            p_walk(a, me, false);
            p_emote(a, me, 453);
        }
        1 => {
            let Some(pg) = player_guid else { return };
            let b = ap
                .map(|u| u.position)
                .or(saved_pos)
                .unwrap_or(ctx.creature.position);
            let dst = Position::new(b.x - 2.0, b.y - 1.5, b.z + 2.5, b.orientation);
            p_move(a, me, 0, dst);
            p_note(a, "valkyr_reveal", format!("target={pg} visible=true"));
        }
        2 => {
            if let Some(pg) = player_guid
                && !res_req
            {
                p_emote(a, me, 402);
                p_cast(a, me, pg, SPELL_REVIVE, true);
                p_talk(a, me, 0, Some(pg));
            }
        }
        3 => p_note(a, "valkyr_visibility", "visible=false".to_owned()),
        4 => {
            a.push(Act::DespawnSelf { delay_ms: 0 });
            let _ = cleanup_state(me);
        }
        _ => {}
    }
}

/// C++ `npc_valkyr_battle_maiden` (`ScarletEnclave/zone_the_scarlet_enclave.cpp:38-138`).
fn valkyr_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => {
            with_state(me, |st| {
                st.set_flag(0, true);
                (st.u32_slots[0], st.phase) = (500, 0);
            });
            let (p, a) = (ctx.creature.position, &mut ctx.actions);
            let msg = "active=true far_visible=true visible=false can_fly=true".to_owned();
            p_note(a, "valkyr_setup", msg);
            let dst = Position::new(p.x - 3.5, p.y - 5.0, p.z + 4.0, 0.0);
            p_move(a, me, 0, dst);
        }
        CH::IsSummonedBy => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let (pg, q) = (p.guid, p.position);
                with_state(me, |st| {
                    valkyr_init(st);
                    st.guid_slots[0] = pg;
                    (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]) = (q.x, q.y, q.z);
                    st.set_flag(1, true);
                });
            }
        }
        CH::SetData if ctx.data_id == 1 => with_state(me, |st| st.set_flag(2, ctx.data_value != 0)),
        CH::SetGuidData if ctx.data_guid.is_player() => with_state(me, |st| {
            valkyr_init(st);
            st.guid_slots[0] = ctx.data_guid;
        }),
        CH::UpdateAi => valkyr_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `player_teleport_to_tanaan` (`zone_blasted_lands.cpp:74-84`).
fn tanaan_movie(ctx: &mut PlayerScriptCtxLikeCpp, hook: PH) {
    if hook == PH::OnMovieComplete && ctx.movie_id == MOVIE_INTO_THE_PORTAL {
        let p = ctx.player.guid;
        p_cast(&mut ctx.actions, p, p, SPELL_TELEPORT_TO_TANAAN, true);
    }
}

/// C++ `npc_frozen_mountaineer` (`zone_dun_morogh.cpp:35-84`).
fn frozen_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.clear_events();
                st.set_flag(0, false);
            });
            let a = &mut ctx.actions;
            p_cast(a, me, me, SPELL_SUMMON_FROZEN_TOMB, true);
            p_cast(a, me, me, SPELL_FREEZE_ANIM, true);
        }
        CH::SetData if ctx.data_value == 1 => {
            let ok = with_state(me, |st| {
                if st.has_flag(0) {
                    return false;
                }
                st.set_flag(0, true);
                st.schedule_event(1, 3_000);
                true
            });
            if !ok {
                return;
            }
            let a = &mut ctx.actions;
            for sid in [SPELL_SUMMON_FROZEN_TOMB, SPELL_FREEZE_ANIM] {
                a.push(Act::remove_aura(me, sid, None));
            }
            for &sid in &ctx.creature.active_aura_spell_ids {
                if sid != SPELL_SUMMON_FROZEN_TOMB && sid != SPELL_FREEZE_ANIM {
                    a.push(Act::remove_aura(me, sid, None));
                }
            }
            p_talk(a, me, 0, None);
        }
        CH::UpdateAi => {
            if with_state(me, |st| {
                st.has_flag(0) && st.update_events(ctx.diff_ms).contains(&1)
            }) {
                let (p, a) = (ctx.creature.position, &mut ctx.actions);
                let (dx, dy) = (p.orientation.cos() * 15.0, p.orientation.sin() * 15.0);
                p_move(a, me, 0, Position::xyz(p.x + dx, p.y + dy, p.z));
                a.push(Act::DespawnSelf { delay_ms: 2_000 });
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn wounded_mtn_update(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let snap = with_state(me, |st| {
        if !st.has_flag(0) {
            return None;
        }
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            if ev == 1 {
                st.schedule_event(2, 1_000);
            } else if ev == 2 {
                st.schedule_event(3, 5_000);
            }
        }
        let f = st.f32_slots;
        let j = st.has_flag(2).then(|| Position::xyz(f[1], f[2], f[3]));
        Some((due, st.guid_slots[0], f[0], j))
    });
    let Some((due, pg, angle, cached_j)) = snap else {
        return;
    };
    for ev in due {
        match ev {
            1 => {
                let o = ctx
                    .actor
                    .as_ref()
                    .filter(|a| a.guid == pg)
                    .map_or(angle, |p| pos.angle_to(&p.position));
                let dst = Position::new(pos.x, pos.y, pos.z, o);
                p_move(&mut ctx.actions, me, POINT_ID_FACING, dst);
            }
            2 => p_talk(&mut ctx.actions, me, 0, (!pg.is_empty()).then_some(pg)),
            3 => {
                let jp = near_actor(ctx, 75.0, |a| {
                    a.is_creature && a.is_alive && a.entry == NPC_JOREN_IRONSTOCK
                })
                .map(|a| a.position)
                .or_else(|| cached_j.filter(|&p| dist_3d(pos, p) <= 75.0));
                let a = &mut ctx.actions;
                if let Some(p) = jp {
                    p_move(a, me, 0, p);
                }
                a.push(Act::DespawnSelf { delay_ms: 5_000 });
            }
            _ => {}
        }
    }
}

/// C++ `npc_wounded_coldridge_mountaineer` (`zone_dun_morogh_area_coldridge_valley.cpp:44-117`).
fn wounded_mtn_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.clear_events();
                st.set_flag(0, false);
                st.guid_slots[0] = ObjectGuid::EMPTY;
            });
            p_cast(&mut ctx.actions, me, me, SPELL_LOW_HEALTH, false);
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = near_actor(ctx, 75.0, |a| {
                a.is_creature && a.is_alive && a.entry == NPC_JOREN_IRONSTOCK
            }) {
                let p = a.position;
                with_state(me, |st| {
                    (st.f32_slots[1], st.f32_slots[2], st.f32_slots[3]) = (p.x, p.y, p.z);
                    st.set_flag(2, true);
                });
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_HEAL_WOUNDED_MOUNTAINEER => {
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let angle = ctx.creature.position.angle_to(&p.position);
            let ok = with_state(me, |st| {
                if st.has_flag(0) {
                    return false;
                }
                st.set_flag(0, true);
                (st.guid_slots[0], st.f32_slots[0]) = (p.guid, angle);
                st.schedule_event(1, 2_000);
                true
            });
            if ok {
                let (flags, stand_state) = (
                    UnitFlags::IMMUNE_TO_NPC.bits(),
                    UnitStandStateType::Stand as u8,
                );
                let a = &mut ctx.actions;
                a.push(Act::SetUnitFlags { target: me, flags });
                a.push(Act::SetStandState {
                    target: me,
                    stand_state,
                });
            }
        }
        CH::UpdateAi => wounded_mtn_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_wounded_milita` (`zone_dun_morogh_area_coldridge_valley.cpp:130-197`).
fn milita_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => {
            let pct = rng_range(15, 55);
            with_state(me, |st| {
                st.clear_events();
                st.set_flag(0, false);
                st.u32_slots[0] = pct;
            });
            if hook == CH::Reset {
                ctx.push_action(Act::SetHpPct {
                    target: me,
                    pct: pct as f32,
                });
            }
        }
        CH::SpellHit => {
            with_state(me, |st| {
                if st.u32_slots[0] == 0 {
                    st.u32_slots[0] = rng_range(15, 55);
                }
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(4, 30_000);
                }
            });
            if ctx.spell_id == SPELL_FLASH_HEAL
                && let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player)
            {
                let (player, creature_entry) = (p.guid, QUEST_KILL_CREDIT_MILITA);
                ctx.push_action(Act::KillCredit {
                    player,
                    creature_entry,
                });
            }
        }
        CH::UpdateAi => {
            let pct = with_state(me, |st| {
                (st.has_flag(0) && st.update_events(ctx.diff_ms).contains(&4)).then(|| {
                    st.set_flag(0, false);
                    if st.u32_slots[0] == 0 {
                        rng_range(15, 55)
                    } else {
                        st.u32_slots[0]
                    }
                })
            });
            if let Some(p) = pct {
                ctx.push_action(Act::SetHpPct {
                    target: me,
                    pct: p as f32,
                });
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn milos_say_step(ev: u32) -> Option<(u8, Option<(u32, u32)>)> {
    const NEXT: [u32; 7] = [6_000, 11_000, 11_000, 18_000, 11_000, 14_000, 0];
    (6..=12).contains(&ev).then(|| {
        let idx = (ev - 6) as usize;
        (idx as u8, (NEXT[idx] != 0).then_some((ev + 1, NEXT[idx])))
    })
}

fn milos_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        if !st.has_flag(0) {
            return None;
        }
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            if ev == 5 {
                st.schedule_event(6, 5_000);
            } else if let Some((_, Some((ne, d)))) = milos_say_step(ev) {
                st.schedule_event(ne, d);
            } else if ev == 13 {
                st.set_flag(0, false);
            }
        }
        Some((due, st.guid_slots[0]))
    });
    let Some((due, milo)) = step else {
        return;
    };
    let a = &mut ctx.actions;
    for ev in due {
        if ev == 5 {
            p_smooth(a, me, KHARANOS_PATH, false, true);
        } else if let Some((id, _)) = milos_say_step(ev) {
            p_talk_if(a, milo, id, Some(me));
        } else if ev == 13 {
            for &sid in &ctx.creature.active_aura_spell_ids {
                a.push(Act::remove_aura(me, sid, None));
            }
            p_note(a, "remove_all_auras", format!("target={me}"));
            if !milo.is_empty() {
                p_despawn(a, milo, 0);
            }
        }
    }
}

/// C++ `npc_milos_gyro` (`zone_dun_morogh_area_coldridge_valley.cpp:255-364`).
fn milos_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.guid_slots[0] = ObjectGuid::EMPTY;
            st.set_flag(0, false);
        }),
        CH::PassengerBoarded if ctx.apply => {
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let (pos, pg) = (ctx.creature.position, p.guid);
            let known = (!ctx.data_guid.is_empty() && ctx.data_guid.entry() == NPC_MILO)
                .then_some(ctx.data_guid);
            let a = &mut ctx.actions;
            p_summon(a, pg, NPC_MILO, pos, 0, SUM_CORPSE);
            with_state(me, |st| {
                st.set_flag(0, true);
                if let Some(m) = known {
                    st.guid_slots[0] = m;
                }
                st.schedule_event(5, 1_000);
            });
            if let Some(m) = known {
                p_cast(a, m, me, SPELL_RIDE_VEHICLE, false);
            }
        }
        CH::JustSummoned => {
            if let Some(m) = ctx.actor.as_ref().filter(|a| a.entry == NPC_MILO) {
                let g = m.guid;
                with_state(me, |st| st.guid_slots[0] = g);
                p_cast(&mut ctx.actions, g, me, SPELL_RIDE_VEHICLE, false);
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
        }
        CH::MovementInform
            if ctx.movement_type == EFFECT_MOTION_TYPE
                && ctx.movement_point_id == (KHARANOS_PATH.len() / 3) as u32 =>
        {
            sched(me, 13, 1_000);
        }
        CH::UpdateAi => milos_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `boss_twilight_corrupter` (`zone_duskwood.cpp:51-134`).
fn corrupter_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            (st.u32_slots[0], st.guid_slots[0]) = (0, ObjectGuid::EMPTY);
        }),
        CH::JustEngagedWith => {
            p_talk(&mut ctx.actions, me, 1, None);
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = v;
                st.schedule_event(1, 15_000);
                st.schedule_event(2, 30_000);
            });
        }
        CH::KilledUnit => {
            let Some(v) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let vg = v.guid;
            let lvl = with_state(me, |st| {
                st.u32_slots[0] = st.u32_slots[0].saturating_add(1) % 3;
                st.u32_slots[0] == 0
            });
            let a = &mut ctx.actions;
            p_talk(a, me, 2, Some(vg));
            if lvl {
                p_cast(a, me, me, SPELL_LEVEL_UP, true);
            }
        }
        CH::UpdateAi if ctx.creature.in_combat => {
            let (due, fb) = with_state(me, |st| {
                let events = st.update_events(ctx.diff_ms);
                for &ev in &events {
                    if ev == 1 {
                        st.schedule_event(1, rng_range(15_000, 19_000));
                    } else if ev == 2 {
                        st.schedule_event(2, 45_000);
                    }
                }
                (events, st.guid_slots[0])
            });
            let ap = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid);
            let tgt = ap.or_else(|| fb.is_player().then_some(fb));
            let a = &mut ctx.actions;
            for ev in due {
                if ev == 1 {
                    p_cast(a, me, me, SPELL_SOUL_CORRUPTION, false);
                } else if ev == 2
                    && let Some(t) = tgt
                {
                    p_cast(a, me, t, SPELL_CREATURE_OF_NIGHTMARE, false);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `24` Eastern Kingdoms core non-spell world scripts into `reg`.
pub(crate) fn register_ek_core(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, IsSummonedBy as Is, JustAppeared as Ja, JustEngagedWith as Je,
        JustSummoned as Js, KilledUnit as Ku, MoveInLineOfSight as Los, MovementInform as Mi,
        PassengerBoarded as Pb, Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh,
        UpdateAi as Ua,
    };
    let n = SCRIPT_NAMES_EK_CORE;
    reg_creatures(
        reg,
        &[
            (n[0], &[Ja, Rs, Is, Sd, Sg, Ua, Cr], valkyr_ai),
            (n[2], &[Rs, Sd, Ua, Cr], frozen_ai),
            (n[3], &[Rs, Los, Sh, Ua, Cr], wounded_mtn_ai),
            (n[4], &[Ja, Rs, Sh, Ua, Cr], milita_ai),
            (n[5], &[Rs, Pb, Js, Sg, Mi, Ua, Cr], milos_ai),
            (n[6], &[Rs, Je, Ku, Ua, Cr], corrupter_ai),
        ],
    );
    reg.register_player_script(
        n[1],
        PlayerScriptHandlerLikeCpp::new(&[PH::OnMovieComplete], tanaan_movie),
    );
    super::ek_core_2::register_elwynn_eversong_hinterlands(reg);
    super::ek_core_3::register_queldanas_redridge_undercity(reg);
}
