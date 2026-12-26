// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard D / `northrend_b`, part 3):
//! - `zone_icecrown.cpp` (part 2, `1`): `npc_blessed_banner`.
//! - `zone_storm_peaks.cpp` (part 1, `4`): `npc_brunnhildar_prisoner`,
//!   `npc_freed_protodrake`, `npc_icefang`, `npc_hyldsmeet_protodrake`.

use wow_constants::object::TempSummonType;
use wow_core::ObjectGuid;

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    get_world_script_state_like_cpp as get_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_b1::{
    WAYPOINT_MOTION_TYPE, cast, despawn_self, move_point, note, pos4, set_facing, set_home_pos,
    start_attack, summon, talk, unit_entry,
};

// ---- Icecrown: Blessed Banner (`zone_icecrown.cpp:291-650`) ----
const SPELL_THREAT_PULSE: u32 = 58_113;
const SPELL_CRUSADERS_SPIRE_VICTORY: u32 = 58_084;
const NPC_CRUSADER_LORD_DALFORS: u32 = 31_003;
const NPC_ARGENT_BATTLE_PRIEST: u32 = 30_919;
const NPC_ARGENT_MASON: u32 = 30_900;
const NPC_REANIMATED_CAPTAIN: u32 = 30_986;
const NPC_SCOURGE_DRUDGE: u32 = 30_984;
const NPC_HIDEOUS_PLAGUEBRINGER: u32 = 30_987;
const NPC_HALOF_THE_DEATHBRINGER: u32 = 30_989;
const NPC_LK: u32 = 31_013;
const BANNER_SAY: u8 = 0;
const DALFORS_SAY_PRE_1: u8 = 0;
const DALFORS_SAY_PRE_2: u8 = 1;
const DALFORS_SAY_START: u8 = 2;
const DALFORS_YELL_FINISHED: u8 = 3;
const LK_TALK_1: u8 = 0;
const LK_TALK_2: u8 = 1;
const LK_TALK_3: u8 = 2;
const LK_TALK_4: u8 = 3;
const EVENT_BANNER_SPAWN: u32 = 1;
const EVENT_BANNER_INTRO_1: u32 = 2;
const EVENT_BANNER_INTRO_2: u32 = 3;
const EVENT_BANNER_INTRO_3: u32 = 4;
const EVENT_BANNER_MASON_ACTION: u32 = 5;
const EVENT_BANNER_START_FIGHT: u32 = 6;
const EVENT_BANNER_WAVE_SPAWN: u32 = 7;
const EVENT_BANNER_HALOF: u32 = 8;
const EVENT_BANNER_ENDED: u32 = 9;
const FLAG_BANNER_HALOF_SPAWNED: u8 = 0;
const FLAG_BANNER_HALOF_DEAD: u8 = 1;
const FLAG_BANNER_VICTORY_DONE: u8 = 2;

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const DALFORS_POS: [(f32, f32, f32, f32); 3] = [
    (6458.703, 403.858, 490.498, 3.1205),
    (6422.950, 423.335, 510.451, 0.0),
    (6426.343, 420.515, 508.650, 0.0),
];

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const PRIEST_SPAWN_POS: [(f32, f32, f32, f32); 3] = [
    (6462.025, 403.681, 489.721, 3.1007),
    (6463.969, 407.198, 489.240, 2.2689),
    (6464.371, 400.944, 489.186, 6.1610),
];

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const PRIEST_INTRO_POS: [(f32, f32, f32, f32); 3] = [
    (6421.480, 423.576, 510.781, 5.7421),
    (6419.778, 421.404, 510.972, 5.7421),
    (6423.516, 425.782, 510.774, 5.7421),
];

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const MASON_SPAWN_POS: [(f32, f32, f32, f32); 3] = [
    (6462.929, 409.826, 489.392, 3.0968),
    (6462.650, 405.670, 489.576, 2.9414),
    (6462.646, 401.218, 489.601, 2.7864),
];

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const MASON_INTRO_POS: [(f32, f32, f32, f32); 3] = [
    (6428.163, 421.960, 508.297, 0.0),
    (6426.250, 419.194, 508.219, 0.0),
    (6423.855, 416.598, 508.305, 0.0),
];

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const MASON_ACTION_POS: [(f32, f32, f32, f32); 3] = [
    (6414.335, 454.904, 511.395, 2.8972),
    (6415.014, 446.849, 511.395, 3.1241),
    (6417.070, 438.824, 511.395, 3.6651),
];

// ---- Storm Peaks: Brunnhildar Prisoner (`zone_storm_peaks.cpp:38-98`) ----
const SPELL_ICE_PRISON: u32 = 54_894;
const SPELL_ICE_LANCE: u32 = 55_046;
const SPELL_FREE_PRISONER: u32 = 55_048;
const SPELL_RIDE_DRAKE: u32 = 55_074;
const SPELL_SHARD_IMPACT: u32 = 55_047;
const FLAG_PRISONER_FREED: u8 = 0;

// ---- Storm Peaks: Freed Protodrake (`zone_storm_peaks.cpp:104-182`) ----
const NPC_DRAKE: u32 = 29_709;
const AREA_VALLEY_OF_ANCIENT_WINTERS: u32 = 4_437;
const TEXT_DRAKE_EMOTE: u8 = 0;
const SPELL_KILL_CREDIT_PRISONER: u32 = 55_144;
const SPELL_SUMMON_LIBERATED: u32 = 55_073;
const SPELL_KILL_CREDIT_DRAKE: u32 = 55_143;
const EVENT_DRAKE_CHECK_AREA: u32 = 1;
const EVENT_DRAKE_REACHED_HOME: u32 = 2;
const FLAG_DRAKE_SEAT_TRACKED: u8 = 0;

// ---- Storm Peaks: Icefang & Hyldsmeet (`zone_storm_peaks.cpp:184-253`) ----
const PATH_ESCORT_ICEFANG: u32 = 236_818;
const NPC_HYLDSMEET_DRAKERIDER: u32 = 29_694;
const ACCESSORY_RESPAWN_MS: u32 = 5 * 60 * 1_000;

fn banner_despawn_all_and_self(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let summons = with_state(me, |st| std::mem::take(&mut st.tracked_guids));
    for target in summons {
        ctx.push_action(Act::DespawnTarget {
            target,
            delay_ms: 0,
        });
    }
    despawn_self(ctx, 0);
}

fn banner_just_summoned(ctx: &mut Ctx) {
    let Some((s_guid, s_entry)) = ctx.actor.as_ref().map(|s| (s.guid, unit_entry(s))) else {
        return;
    };
    let me = ctx.creature.guid;
    let (priest_idx, mason_idx) = with_state(me, |st| {
        st.track_guid_once(s_guid);
        match s_entry {
            NPC_CRUSADER_LORD_DALFORS => {
                st.guid_slots[0] = s_guid;
                (None, None)
            }
            NPC_ARGENT_BATTLE_PRIEST => {
                let idx = st.u32_slots[1] as usize;
                st.u32_slots[1] = st.u32_slots[1].saturating_add(1);
                (Some(idx), None)
            }
            NPC_ARGENT_MASON => {
                let idx = st.u32_slots[2] as usize;
                st.u32_slots[2] = st.u32_slots[2].saturating_add(1);
                (None, Some(idx))
            }
            NPC_HALOF_THE_DEATHBRINGER => {
                st.guid_slots[1] = s_guid;
                st.set_flag(FLAG_BANNER_HALOF_SPAWNED, true);
                (None, None)
            }
            _ => (None, None),
        }
    });
    match s_entry {
        NPC_CRUSADER_LORD_DALFORS => move_point(ctx, s_guid, 0, pos4(DALFORS_POS[1])),
        NPC_ARGENT_BATTLE_PRIEST => {
            if let Some(pos) = priest_idx.and_then(|i| PRIEST_INTRO_POS.get(i)) {
                move_point(ctx, s_guid, 0, pos4(*pos));
            }
        }
        NPC_ARGENT_MASON => {
            if let Some(pos) = mason_idx.and_then(|i| MASON_INTRO_POS.get(i)) {
                move_point(ctx, s_guid, 0, pos4(*pos));
            }
        }
        NPC_SCOURGE_DRUDGE
        | NPC_HIDEOUS_PLAGUEBRINGER
        | NPC_REANIMATED_CAPTAIN
        | NPC_HALOF_THE_DEATHBRINGER => {
            set_home_pos(ctx, s_guid, pos4(DALFORS_POS[2]));
            start_attack(ctx, s_guid, me);
        }
        _ => {}
    }
}

fn banner_handle_intro_3(ctx: &mut Ctx, dalfors: ObjectGuid) {
    let me = ctx.creature.guid;
    let (priests, masons): (Vec<ObjectGuid>, Vec<ObjectGuid>) = with_state(me, |st| {
        let p = st
            .tracked_guids
            .iter()
            .copied()
            .filter(|g| g.entry() == NPC_ARGENT_BATTLE_PRIEST)
            .take(3)
            .collect();
        let m = st
            .tracked_guids
            .iter()
            .copied()
            .filter(|g| g.entry() == NPC_ARGENT_MASON)
            .take(3)
            .collect();
        (p, m)
    });
    if !dalfors.is_empty() {
        let fight = pos4(DALFORS_POS[2]);
        move_point(ctx, dalfors, 0, fight);
        set_home_pos(ctx, dalfors, fight);
    }
    for (idx, priest) in priests.into_iter().enumerate() {
        let pos = pos4(PRIEST_INTRO_POS[idx]);
        set_facing(ctx, priest, pos.orientation);
        set_home_pos(ctx, priest, pos);
    }
    for (idx, mason) in masons.into_iter().enumerate() {
        let pos = pos4(MASON_ACTION_POS[idx]);
        move_point(ctx, mason, 0, pos);
        set_home_pos(ctx, mason, pos);
    }
    with_state(me, |st| {
        st.schedule_event(EVENT_BANNER_START_FIGHT, 5_000);
        st.schedule_event(EVENT_BANNER_MASON_ACTION, 15_000);
    });
}

fn banner_handle_wave(ctx: &mut Ctx, lk: ObjectGuid) {
    let me = ctx.creature.guid;
    let phase = with_state(me, |st| st.u32_slots[0]);
    if !lk.is_empty() {
        if phase == 3 {
            talk(ctx, lk, LK_TALK_2, None);
        } else if phase == 6 {
            talk(ctx, lk, LK_TALK_3, None);
        }
    }
    let stype = TempSummonType::CorpseTimedDespawn;
    summon(
        ctx,
        NPC_SCOURGE_DRUDGE,
        pos4(MASON_SPAWN_POS[2]),
        30_000,
        stype,
    );
    let pair_entry = if rng_range(0, 1) == 0 {
        NPC_HIDEOUS_PLAGUEBRINGER
    } else {
        NPC_REANIMATED_CAPTAIN
    };
    summon(ctx, pair_entry, pos4(MASON_SPAWN_POS[0]), 30_000, stype);
    summon(ctx, pair_entry, pos4(MASON_SPAWN_POS[1]), 30_000, stype);
    let next_phase = phase.saturating_add(1);
    let next_ev = if next_phase < 8 {
        EVENT_BANNER_WAVE_SPAWN
    } else {
        EVENT_BANNER_HALOF
    };
    let delay = rng_range(10_000, 20_000);
    with_state(me, |st| {
        st.u32_slots[0] = next_phase;
        st.schedule_event(next_ev, delay);
    });
}

fn banner_spawn_allies(ctx: &mut Ctx) {
    let stype = TempSummonType::CorpseTimedDespawn;
    summon(
        ctx,
        NPC_CRUSADER_LORD_DALFORS,
        pos4(DALFORS_POS[0]),
        30_000,
        stype,
    );
    for p in PRIEST_SPAWN_POS {
        summon(ctx, NPC_ARGENT_BATTLE_PRIEST, pos4(p), 30_000, stype);
    }
    for m in MASON_SPAWN_POS {
        summon(ctx, NPC_ARGENT_MASON, pos4(m), 30_000, stype);
    }
    with_state(ctx.creature.guid, |st| {
        st.schedule_event(EVENT_BANNER_INTRO_1, 15_000);
    });
}

fn banner_handle_mason_action(ctx: &mut Ctx) {
    let masons: Vec<ObjectGuid> = with_state(ctx.creature.guid, |st| {
        st.tracked_guids
            .iter()
            .copied()
            .filter(|g| g.entry() == NPC_ARGENT_MASON)
            .take(3)
            .collect()
    });
    for (idx, mason) in masons.into_iter().enumerate() {
        set_facing(ctx, mason, MASON_ACTION_POS[idx].3);
        ctx.push_action(Act::SetData {
            target: mason,
            id: 1,
            value: 1,
        });
    }
}

fn banner_handle_event(ctx: &mut Ctx, ev: u32, dalfors: ObjectGuid, lk: ObjectGuid) -> bool {
    let me = ctx.creature.guid;
    let stype = TempSummonType::CorpseTimedDespawn;
    match ev {
        EVENT_BANNER_SPAWN => banner_spawn_allies(ctx),
        EVENT_BANNER_INTRO_1 => {
            if !dalfors.is_empty() {
                talk(ctx, dalfors, DALFORS_SAY_PRE_1, None);
            }
            with_state(me, |st| st.schedule_event(EVENT_BANNER_INTRO_2, 5_000));
        }
        EVENT_BANNER_INTRO_2 => {
            if !dalfors.is_empty() {
                set_facing(ctx, dalfors, 6.215);
                talk(ctx, dalfors, DALFORS_SAY_PRE_2, None);
            }
            with_state(me, |st| st.schedule_event(EVENT_BANNER_INTRO_3, 5_000));
        }
        EVENT_BANNER_INTRO_3 => banner_handle_intro_3(ctx, dalfors),
        EVENT_BANNER_MASON_ACTION => banner_handle_mason_action(ctx),
        EVENT_BANNER_START_FIGHT => {
            if !lk.is_empty() {
                talk(ctx, lk, LK_TALK_1, None);
            }
            if !dalfors.is_empty() {
                talk(ctx, dalfors, DALFORS_SAY_START, None);
            }
            with_state(me, |st| st.schedule_event(EVENT_BANNER_WAVE_SPAWN, 1_000));
        }
        EVENT_BANNER_WAVE_SPAWN => banner_handle_wave(ctx, lk),
        EVENT_BANNER_HALOF => {
            if !lk.is_empty() {
                talk(ctx, lk, LK_TALK_4, None);
            }
            for pos in [MASON_SPAWN_POS[0], MASON_SPAWN_POS[1]] {
                summon(ctx, NPC_SCOURGE_DRUDGE, pos4(pos), 30_000, stype);
            }
            summon(
                ctx,
                NPC_HALOF_THE_DEATHBRINGER,
                pos4(DALFORS_POS[0]),
                30_000,
                stype,
            );
            with_state(me, |st| st.set_flag(FLAG_BANNER_HALOF_SPAWNED, true));
        }
        EVENT_BANNER_ENDED => {
            banner_despawn_all_and_self(ctx);
            return true;
        }
        _ => {}
    }
    false
}

fn banner_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, dalfors, lk) = with_state(me, |st| {
        (
            st.update_events(ctx.diff_ms),
            st.guid_slots[0],
            st.guid_slots[2],
        )
    });
    for ev in due {
        if banner_handle_event(ctx, ev, dalfors, lk) {
            return;
        }
    }
    let actor_halof_dead = ctx
        .actor
        .as_ref()
        .is_some_and(|a| !a.is_alive && unit_entry(a) == NPC_HALOF_THE_DEATHBRINGER);
    let victory = with_state(me, |st| {
        let ready = st.u32_slots[0] == 8
            && (st.has_flag(FLAG_BANNER_HALOF_SPAWNED) || !st.guid_slots[1].is_empty())
            && (st.has_flag(FLAG_BANNER_HALOF_DEAD) || actor_halof_dead)
            && !st.has_flag(FLAG_BANNER_VICTORY_DONE);
        if !ready {
            return None;
        }
        st.set_flag(FLAG_BANNER_VICTORY_DONE, true);
        st.guid_slots[1] = ObjectGuid::EMPTY;
        let mut enemies = Vec::new();
        st.tracked_guids.retain(|g| {
            let is_enemy = matches!(
                g.entry(),
                NPC_HIDEOUS_PLAGUEBRINGER
                    | NPC_REANIMATED_CAPTAIN
                    | NPC_SCOURGE_DRUDGE
                    | NPC_HALOF_THE_DEATHBRINGER
            );
            if is_enemy {
                enemies.push(*g);
            }
            !is_enemy
        });
        st.schedule_event(EVENT_BANNER_ENDED, 10_000);
        Some((enemies, st.guid_slots[0]))
    });
    if let Some((enemies, df)) = victory {
        cast(ctx, me, me, SPELL_CRUSADERS_SPIRE_VICTORY, true);
        for target in enemies {
            ctx.push_action(Act::DespawnTarget {
                target,
                delay_ms: 0,
            });
        }
        if !df.is_empty() {
            talk(ctx, df, DALFORS_YELL_FINISHED, None);
        }
    }
}

/// C++ `npc_blessed_banner` (`zone_icecrown.cpp:375-650`).
pub(super) fn blessed_banner(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => note(
            ctx,
            "set_combat_movement",
            format!("target={me} enabled=false"),
        ),
        CH::Reset => {
            with_state(me, |st| {
                st.reset();
                st.schedule_event(EVENT_BANNER_SPAWN, 3_000);
            });
            note(
                ctx,
                "set_regenerate_health",
                format!("target={me} enabled=false"),
            );
            cast(ctx, me, me, SPELL_THREAT_PULSE, false);
            talk(ctx, me, BANNER_SAY, None);
        }
        CH::JustEngagedWith => ctx.handled = true,
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref().filter(|u| {
                u.is_creature
                    && unit_entry(u) == NPC_LK
                    && dist_3d(ctx.creature.position, u.position) <= 100.0
            }) {
                let lk = a.guid;
                with_state(me, |st| st.guid_slots[2] = lk);
            }
            ctx.handled = true;
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == 1 || ctx.data_guid.entry() == NPC_LK) =>
        {
            let lk = ctx.data_guid;
            with_state(me, |st| st.guid_slots[2] = lk);
        }
        CH::JustSummoned => banner_just_summoned(ctx),
        CH::SummonedCreatureDies => {
            if let Some(s) = ctx.actor.as_ref() {
                let (sg, se) = (s.guid, unit_entry(s));
                with_state(me, |st| {
                    if se == NPC_HALOF_THE_DEATHBRINGER
                        || (!st.guid_slots[1].is_empty() && sg == st.guid_slots[1])
                    {
                        st.set_flag(FLAG_BANNER_HALOF_DEAD, true);
                    }
                });
            }
        }
        CH::SummonedCreatureDespawn => {
            if let Some(sg) = ctx.actor.as_ref().map(|s| s.guid) {
                with_state(me, |st| st.tracked_guids.retain(|&g| g != sg));
            }
        }
        CH::JustDied => banner_despawn_all_and_self(ctx),
        CH::UpdateAi => banner_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_brunnhildar_prisoner` (`zone_storm_peaks.cpp:47-98`).
pub(super) fn brunnhildar_prisoner(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => {
            with_state(me, |st| st.set_flag(FLAG_PRISONER_FREED, false));
            cast(ctx, me, me, SPELL_ICE_PRISON, true);
        }
        CH::UpdateAi => {
            let freed = with_state(me, |st| st.has_flag(FLAG_PRISONER_FREED));
            if freed && ctx.creature.vehicle_guid.is_none() {
                despawn_self(ctx, 0);
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_ICE_LANCE => {
            if ctx.data_id == 1 && ctx.data_value == 0 {
                return;
            }
            let Some(cg) = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    !a.guid.is_empty()
                        && (a.is_creature
                            || a.guid.is_creature_or_vehicle()
                            || a.vehicle_guid.is_some())
                })
                .map(|a| a.guid)
            else {
                return;
            };
            let full = get_state(cg).is_some_and(|st| {
                st.has_flag(FLAG_DRAKE_SEAT_TRACKED)
                    && !st.guid_slots[1].is_empty()
                    && !st.guid_slots[2].is_empty()
                    && !st.guid_slots[3].is_empty()
            });
            if full {
                return;
            }
            cast(ctx, me, me, SPELL_FREE_PRISONER, true);
            cast(ctx, me, cg, SPELL_RIDE_DRAKE, true);
            cast(ctx, me, me, SPELL_SHARD_IMPACT, true);
            with_state(me, |st| st.set_flag(FLAG_PRISONER_FREED, true));
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn freed_protodrake_reached_home(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let seats = with_state(me, |st| st.guid_slots);
    let player = seats[0];
    if !player.is_player() {
        return;
    }
    for prisoner in seats.into_iter().skip(1) {
        if prisoner.is_empty() {
            continue;
        }
        if !prisoner.is_creature_or_vehicle() {
            return;
        }
        cast(ctx, prisoner, player, SPELL_KILL_CREDIT_PRISONER, true);
        cast(ctx, prisoner, prisoner, SPELL_SUMMON_LIBERATED, true);
        note(ctx, "exit_vehicle", format!("unit={prisoner} vehicle={me}"));
    }
    cast(ctx, me, me, SPELL_KILL_CREDIT_DRAKE, true);
    note(ctx, "exit_vehicle", format!("unit={player} vehicle={me}"));
    with_state(me, |st| st.guid_slots = [ObjectGuid::EMPTY; 4]);
}

/// C++ `npc_freed_protodrake` (`zone_storm_peaks.cpp:120-182`).
pub(super) fn freed_protodrake(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.schedule_event(EVENT_DRAKE_CHECK_AREA, 5_000);
            st.set_flag(FLAG_DRAKE_SEAT_TRACKED, true);
        }),
        CH::PassengerBoarded => {
            let Ok(seat) = usize::try_from(ctx.seat_id) else {
                return;
            };
            if seat >= 4 {
                return;
            }
            let actor_guid = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty());
            with_state(me, |st| {
                st.set_flag(FLAG_DRAKE_SEAT_TRACKED, true);
                if ctx.apply {
                    if let Some(g) = actor_guid {
                        st.guid_slots[seat] = g;
                    }
                } else if actor_guid.is_none_or(|g| st.guid_slots[seat] == g) {
                    st.guid_slots[seat] = ObjectGuid::EMPTY;
                }
            });
        }
        CH::MovementInform
            if ctx.movement_type == WAYPOINT_MOTION_TYPE && ctx.movement_point_id == 15 =>
        {
            with_state(me, |st| st.schedule_event(EVENT_DRAKE_REACHED_HOME, 2_000));
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                match ev {
                    EVENT_DRAKE_CHECK_AREA => {
                        let area = if ctx.creature.area_id != 0 {
                            ctx.creature.area_id
                        } else {
                            ctx.actor.as_ref().map_or(0, |a| a.area_id)
                        };
                        if area == AREA_VALLEY_OF_ANCIENT_WINTERS {
                            let seat0 = with_state(me, |st| st.guid_slots[0]);
                            let passenger = (!seat0.is_empty()).then_some(seat0).or_else(|| {
                                ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid)
                            });
                            if let Some(p_guid) = passenger {
                                talk(ctx, me, TEXT_DRAKE_EMOTE, Some(p_guid));
                                ctx.push_action(Act::StartWaypoint {
                                    target: me,
                                    path_id: NPC_DRAKE << 3,
                                    repeat: false,
                                });
                            }
                        } else {
                            with_state(me, |st| st.schedule_event(EVENT_DRAKE_CHECK_AREA, 5_000));
                        }
                    }
                    EVENT_DRAKE_REACHED_HOME => freed_protodrake_reached_home(ctx),
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_icefang` (`zone_storm_peaks.cpp:186-216`).
pub(super) fn icefang(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::PassengerBoarded if ctx.apply => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) {
                with_state(me, |st| st.guid_slots[0] = pg);
                ctx.push_action(Act::SetWalk {
                    target: me,
                    walk: true,
                });
                ctx.push_action(Act::StartWaypoint {
                    target: me,
                    path_id: PATH_ESCORT_ICEFANG,
                    repeat: false,
                });
            }
        }
        CH::JustEngagedWith | CH::JustDied | CH::OnCharmed => ctx.handled = true,
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_hyldsmeet_protodrake` (`zone_storm_peaks.cpp:223-253`).
pub(super) fn hyldsmeet_protodrake(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.u32_slots[0] = 0),
        CH::PassengerBoarded if !ctx.apply => {
            if ctx
                .actor
                .as_ref()
                .is_some_and(|a| unit_entry(a) == NPC_HYLDSMEET_DRAKERIDER)
            {
                with_state(me, |st| st.u32_slots[0] = ACCESSORY_RESPAWN_MS);
            }
        }
        CH::UpdateAi => {
            let diff = ctx.diff_ms;
            let respawn = with_state(me, |st| {
                let timer = st.u32_slots[0];
                if timer == 0 {
                    return false;
                }
                if timer <= diff {
                    st.u32_slots[0] = 0;
                    true
                } else {
                    st.u32_slots[0] = timer - diff;
                    false
                }
            });
            if respawn {
                note(
                    ctx,
                    "install_all_accessories",
                    format!("vehicle={me} evade=true"),
                );
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
