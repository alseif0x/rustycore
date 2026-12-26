// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Outland Zone World Scripts (Shard D / `outland_b`, part 3):
//! `zone_shadowmoon_valley.cpp` Battle of the Crimson Watch + Tuber Node (`5`):
//! - `npc_lord_illidan_stormrage`
//! - `go_crystal_prison`
//! - `npc_illidari_spawn`
//! - `npc_torloth_the_magnificent`
//! - `npc_shadowmoon_tuber_node`

use std::sync::{LazyLock, Mutex};

use wow_constants::object::TempSummonType;
use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp,
};

use super::outland_b1::{
    cache_pos, cast, despawn_self, move_point, note, read_pos, set_display, set_stand,
    start_attack, summon, tick_slot_timer, unit_entry,
};

// ---- Battle of the Crimson Watch (`zone_shadowmoon_valley.cpp:653-1269`) ----
const QUEST_BATTLE_OF_THE_CRIMSON_WATCH: u32 = 10_781;
const EVENT_AREA_RADIUS: f32 = 65.0;
const NPC_ILLIDARI_SOLDIER: u32 = 22_075;
const NPC_ILLIDARI_MIND_BREAKER: u32 = 22_074;
const NPC_ILLIDARI_HIGHLORD: u32 = 19_797;
const NPC_TORLOTH_THE_MAGNIFICENT: u32 = 22_076;
const DISPLAY_FELGUARD: u32 = 18_654;
const DISPLAY_DREADLORD: u32 = 19_991;
const EMOTE_ONESHOT_POINT: u32 = 25;
const ACTION_ILLIDAN_LIVE_COUNTER: i32 = 1;
const ACTION_ILLIDAN_START_EVENT: i32 = 2;
const FLAG_ILLIDAN_STARTED: u8 = 0;
const FLAG_ILLIDAN_ANNOUNCED: u8 = 1;
const FLAG_ILLIDAN_PLAYER_POS: u8 = 2;
const FLAG_SPAWN_TIMERS: u8 = 0;
const FLAG_TORLOTH_TIMERS: u8 = 0;
const FLAG_TORLOTH_INIT: u8 = 1;

/// `(creature_flag, timer_ms)`: `0 = Torloth`, `1 = Illidan`.
const TORLOTH_ANIM: [(u8, u32); 7] = [
    (0, 2_000),
    (1, 7_000),
    (0, 3_000),
    (0, 2_000),
    (0, 1_000),
    (0, 3_000),
    (0, 0),
];

/// Exact 16 Crimson Watch wave spawn coordinates `(x, y, z, o)`.
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const SPAWN_LOCATIONS: [(f32, f32, f32, f32); 16] = [
    (-4615.8556, 1342.2532, 139.9, 1.612),
    (-4598.9365, 1377.3182, 139.9, 3.917),
    (-4598.4697, 1360.8999, 139.9, 2.427),
    (-4589.3599, 1369.1061, 139.9, 3.165),
    (-4608.3477, 1386.0076, 139.9, 4.108),
    (-4633.1889, 1359.8033, 139.9, 0.949),
    (-4623.5791, 1351.4574, 139.9, 0.971),
    (-4607.2988, 1351.6099, 139.9, 2.416),
    (-4633.7764, 1376.0417, 139.9, 5.608),
    (-4600.2461, 1369.1240, 139.9, 3.056),
    (-4631.7808, 1367.9459, 139.9, 0.020),
    (-4600.2461, 1369.1240, 139.9, 3.056),
    (-4631.7808, 1367.9459, 139.9, 0.020),
    (-4615.5586, 1353.0031, 139.9, 1.540),
    (-4616.4736, 1384.2170, 139.9, 4.971),
    (-4627.1240, 1378.8752, 139.9, 2.544),
];

/// `(spawn_count, used_spawn_point, creature_id, spawn_timer, yell_timer)`.
const WAVES_INFO: [(u8, usize, u32, u32, u32); 4] = [
    (9, 0, NPC_ILLIDARI_SOLDIER, 10_000, 7_000),
    (2, 9, NPC_ILLIDARI_MIND_BREAKER, 10_000, 7_000),
    (4, 11, NPC_ILLIDARI_HIGHLORD, 10_000, 7_000),
    (1, 15, NPC_TORLOTH_THE_MAGNIFICENT, 10_000, 7_000),
];

/// `(timer1_ms, timer2_ms, spell_id)` from C++ `SpawnCast`.
const SPAWN_CAST: [(u32, u32, u32); 9] = [
    (10_000, 15_000, 35_871), // Soldier: Spellbreaker
    (10_000, 10_000, 38_985), // Mind Breaker: Focused Bursts
    (35_000, 35_000, 22_884), // Mind Breaker: Psychic Scream
    (20_000, 20_000, 17_194), // Mind Breaker: Mind Blast
    (8_000, 15_000, 38_010),  // Highlord: Curse of Flames
    (12_000, 20_000, 16_102), // Highlord: Flamestrike
    (10_000, 15_000, 15_284), // Torloth: Cleave
    (18_000, 20_000, 39_082), // Torloth: Shadowfury
    (25_000, 28_000, 33_961), // Torloth: Spell Reflection
];

// ---- Shadowmoon Tuber Node (`zone_shadowmoon_valley.cpp:1521-1576`) ----
const SPELL_WHISTLE: u32 = 36_652;
const SPELL_SHADOWMOON_TUBER: u32 = 36_462;
const NPC_BOAR_ENTRY: u32 = 21_195;
const GO_SHADOWMOON_TUBER_MOUND: u32 = 184_701;
const POINT_TUBER: u32 = 1;
const TYPE_BOAR: u32 = 1;
const DATA_BOAR: u32 = 1;
const GO_LOOT_STATE_JUST_DEACTIVATED: u8 = 3;

static ILLIDAN_INSTANCES: LazyLock<Mutex<Vec<(ObjectGuid, Position, u16)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn register_illidan_instance(guid: ObjectGuid, pos: Position, map_id: u16) {
    if let Ok(mut list) = ILLIDAN_INSTANCES.lock() {
        if let Some(slot) = list.iter_mut().find(|(g, _, _)| *g == guid) {
            *slot = (guid, pos, map_id);
        } else {
            list.push((guid, pos, map_id));
        }
    }
}

fn unregister_illidan_instance(guid: ObjectGuid) {
    if let Ok(mut list) = ILLIDAN_INSTANCES.lock() {
        list.retain(|(g, _, _)| *g != guid);
    }
}

fn find_nearest_illidan(map_id: u16, pos: Position, max_dist: f32) -> Option<ObjectGuid> {
    let list = ILLIDAN_INSTANCES.lock().ok()?;
    list.iter()
        .filter(|&&(_, _, m)| m == map_id)
        .filter_map(|&(g, p, _)| {
            let d = dist_3d(pos, p);
            (d <= max_dist).then_some((g, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
}

fn illidan_reset_state(me: ObjectGuid) {
    with_state(me, |st| {
        st.guid_slots[0] = ObjectGuid::EMPTY;
        (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (10_000, 7_000, 0);
        (st.u32_slots[3], st.u32_slots[4], st.i32_slots[0]) = (0, 0, 0);
        st.set_flag(FLAG_ILLIDAN_STARTED, false);
        st.set_flag(FLAG_ILLIDAN_ANNOUNCED, false);
        st.set_flag(FLAG_ILLIDAN_PLAYER_POS, false);
    });
}

fn illidan_try_start_event(illidan_guid: ObjectGuid, player_guid: ObjectGuid) -> bool {
    with_state(illidan_guid, |st| {
        if st.has_flag(FLAG_ILLIDAN_STARTED) {
            return false;
        }
        st.guid_slots[0] = player_guid;
        (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (10_000, 7_000, 0);
        (st.u32_slots[3], st.u32_slots[4], st.i32_slots[0]) = (0, 0, 0);
        st.set_flag(FLAG_ILLIDAN_STARTED, true);
        st.set_flag(FLAG_ILLIDAN_ANNOUNCED, false);
        true
    })
}

fn illidan_decrement_live_count(illidan_guid: ObjectGuid) {
    with_state(illidan_guid, |st| {
        st.i32_slots[0] -= 1;
        if st.i32_slots[0] == 0 {
            st.set_flag(FLAG_ILLIDAN_ANNOUNCED, false);
        }
    });
}

fn illidan_summon_next_wave(ctx: &mut Ctx, wave_idx: usize) {
    let me = ctx.creature.guid;
    let (count, loc_index, creature_id, _, _) = WAVES_INFO[wave_idx];
    for idx in 0..usize::from(count) {
        let (x, y, z, o) = SPAWN_LOCATIONS[loc_index + idx];
        summon(
            ctx,
            creature_id,
            Position::new(x, y, z, o),
            60_000,
            TempSummonType::TimedOrDeadDespawn,
        );
    }
    with_state(me, |st| {
        (st.u32_slots[3], st.u32_slots[4]) = (0, 0);
        st.i32_slots[0] += i32::from(count);
        st.u32_slots[2] = (wave_idx + 1) as u32;
        if let Some(&(_, _, _, spawn_t, yell_t)) = WAVES_INFO.get(wave_idx + 1) {
            (st.u32_slots[0], st.u32_slots[1]) = (spawn_t, yell_t);
        }
    });
}

fn illidan_just_summoned(ctx: &mut Ctx) {
    let Some((s_guid, s_entry)) = ctx.actor.as_ref().map(|s| (s.guid, unit_entry(s))) else {
        return;
    };
    let me = ctx.creature.guid;
    let (player_guid, player_pos, display_id) = with_state(me, |st| {
        let disp = if s_entry == NPC_ILLIDARI_SOLDIER {
            if rng_range(0, 2) == 1 && st.u32_slots[3] < 2 {
                st.u32_slots[3] += 1;
                Some(DISPLAY_FELGUARD)
            } else if st.u32_slots[4] < 3 {
                st.u32_slots[4] += 1;
                Some(DISPLAY_DREADLORD)
            } else if st.u32_slots[3] < 2 {
                st.u32_slots[3] += 1;
                Some(DISPLAY_FELGUARD)
            } else {
                None
            }
        } else {
            None
        };
        (
            st.guid_slots[0],
            read_pos(st, FLAG_ILLIDAN_PLAYER_POS),
            disp,
        )
    });
    if let Some(d_id) = display_id {
        set_display(ctx, s_guid, d_id);
    }
    if matches!(
        s_entry,
        NPC_ILLIDARI_SOLDIER | NPC_ILLIDARI_MIND_BREAKER | NPC_ILLIDARI_HIGHLORD
    ) {
        if !player_guid.is_empty()
            && let Some(pos) = player_pos
        {
            move_point(ctx, s_guid, 0, pos);
        }
        with_state(s_guid, |st| st.guid_slots[0] = me);
    } else if s_entry == NPC_TORLOTH_THE_MAGNIFICENT {
        with_state(s_guid, |st| {
            st.guid_slots[0] = me;
            if !player_guid.is_empty() {
                st.guid_slots[1] = player_guid;
            }
        });
    }
}

fn illidan_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let state = with_state(me, |st| {
        let p_guid = st.guid_slots[0];
        if p_guid.is_empty() || !st.has_flag(FLAG_ILLIDAN_STARTED) {
            return None;
        }
        if let Some(a) = ctx
            .actor
            .as_ref()
            .filter(|a| a.is_player && a.guid == p_guid)
        {
            cache_pos(st, a.position, FLAG_ILLIDAN_PLAYER_POS);
        }
        let mut wave_to_summon = None;
        if st.i32_slots[0] == 0 && st.u32_slots[2] < 4 {
            if st.has_flag(FLAG_ILLIDAN_ANNOUNCED) || st.u32_slots[1] > ctx.diff_ms {
                st.u32_slots[1] = st.u32_slots[1].saturating_sub(ctx.diff_ms);
            } else {
                st.set_flag(FLAG_ILLIDAN_ANNOUNCED, true);
            }
            if st.u32_slots[0] <= ctx.diff_ms {
                wave_to_summon = Some(st.u32_slots[2] as usize);
            } else {
                st.u32_slots[0] -= ctx.diff_ms;
            }
        }
        Some((p_guid, wave_to_summon))
    });
    let Some((player_guid, wave_to_summon)) = state else {
        return;
    };
    if let Some(wave_idx) = wave_to_summon {
        illidan_summon_next_wave(ctx, wave_idx);
    }
    let failed = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player && a.guid == player_guid)
        .is_some_and(|p| {
            !p.is_alive || dist_3d(ctx.creature.position, p.position) > EVENT_AREA_RADIUS
        });
    if failed {
        ctx.push_action(Act::FailQuest {
            player: player_guid,
            quest_id: QUEST_BATTLE_OF_THE_CRIMSON_WATCH,
        });
        ctx.push_action(Act::EnterEvadeMode { target: me });
        illidan_reset_state(me);
    }
}

/// C++ `npc_lord_illidan_stormrage` (`zone_shadowmoon_valley.cpp:899-1043, 1172-1235`).
pub(super) fn illidan(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            register_illidan_instance(me, ctx.creature.position, ctx.creature.map_id);
            illidan_reset_state(me);
        }
        CH::Reset => {
            register_illidan_instance(me, ctx.creature.position, ctx.creature.map_id);
            illidan_reset_state(me);
            note(ctx, "set_visible", format!("target={me} visible=false"));
        }
        CH::JustSummoned => illidan_just_summoned(ctx),
        CH::SetGuidData if ctx.data_id == 1 && !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::DoAction if ctx.action_id == ACTION_ILLIDAN_LIVE_COUNTER => {
            illidan_decrement_live_count(me);
        }
        CH::DoAction if ctx.action_id == ACTION_ILLIDAN_START_EVENT => {
            let target = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|a| a.guid)
                .or_else(|| (!ctx.data_guid.is_empty()).then_some(ctx.data_guid));
            if let Some(p_guid) = target {
                let _ = illidan_try_start_event(me, p_guid);
            }
        }
        CH::UpdateAi => illidan_update_ai(ctx),
        CH::CorpseRemoved => {
            unregister_illidan_instance(me);
            let _ = cleanup_state(me);
        }
        _ => {}
    }
}

/// C++ `go_crystal_prison` (`zone_shadowmoon_valley.cpp:1241-1269`).
pub(super) fn crystal_prison(ctx: &mut GameObjectScriptCtxLikeCpp, hook: GH) {
    if hook != GH::OnQuestAccept || ctx.quest_id != QUEST_BATTLE_OF_THE_CRIMSON_WATCH {
        return;
    }
    let Some((p_guid, p_pos)) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player)
        .map(|a| (a.guid, a.position))
    else {
        return;
    };
    if let Some(illidan) = find_nearest_illidan(ctx.map_id, p_pos, 50.0)
        && illidan_try_start_event(illidan, p_guid)
    {
        ctx.handled = true;
    }
}

fn illidari_spawn_init_timers(me: ObjectGuid, entry: u32) {
    with_state(me, |st| {
        if st.has_flag(FLAG_SPAWN_TIMERS) {
            return;
        }
        match entry {
            NPC_ILLIDARI_SOLDIER => st.u32_slots[0] = SPAWN_CAST[0].0 + rng_range(0, 3) * 1_000,
            NPC_ILLIDARI_MIND_BREAKER => {
                st.u32_slots[0] = SPAWN_CAST[1].0 + rng_range(0, 9) * 1_000;
                st.u32_slots[1] = SPAWN_CAST[2].0 + rng_range(0, 3) * 1_000;
                st.u32_slots[2] = SPAWN_CAST[3].0 + rng_range(0, 3) * 1_000;
            }
            NPC_ILLIDARI_HIGHLORD => {
                st.u32_slots[0] = SPAWN_CAST[4].0 + rng_range(0, 3) * 1_000;
                st.u32_slots[1] = SPAWN_CAST[5].0 + rng_range(0, 3) * 1_000;
            }
            _ => {}
        }
        st.set_flag(FLAG_SPAWN_TIMERS, true);
    });
}

fn illidari_spawn_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let (me, entry, diff) = (ctx.creature.guid, unit_entry(&ctx.creature), ctx.diff_ms);
    let victim = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty());
    illidari_spawn_init_timers(me, entry);
    match entry {
        NPC_ILLIDARI_SOLDIER => {
            if tick_slot_timer(me, 0, diff, SPAWN_CAST[0].1 + rng_range(0, 4) * 1_000)
                && let Some(v) = victim
            {
                cast(ctx, me, v, SPAWN_CAST[0].2, false);
            }
        }
        NPC_ILLIDARI_MIND_BREAKER => {
            let t1_due = with_state(me, |st| {
                if st.u32_slots[0] <= diff {
                    true
                } else {
                    st.u32_slots[0] -= diff;
                    false
                }
            });
            if t1_due
                && let Some((is_player, t_guid)) = ctx.actor.as_ref().map(|a| (a.is_player, a.guid))
            {
                if is_player {
                    cast(ctx, me, t_guid, SPAWN_CAST[1].2, false);
                    with_state(me, |st| {
                        st.u32_slots[0] = SPAWN_CAST[1].1 + rng_range(0, 4) * 1_000;
                    });
                } else {
                    with_state(me, |st| st.u32_slots[0] = 2_000);
                }
            }
            if tick_slot_timer(me, 1, diff, SPAWN_CAST[2].1 + rng_range(0, 12) * 1_000)
                && let Some(v) = victim
            {
                cast(ctx, me, v, SPAWN_CAST[2].2, false);
            }
            if tick_slot_timer(me, 2, diff, SPAWN_CAST[3].1 + rng_range(0, 7) * 1_000)
                && let Some(v) = victim
            {
                cast(ctx, me, v, SPAWN_CAST[3].2, false);
            }
        }
        NPC_ILLIDARI_HIGHLORD => {
            if tick_slot_timer(me, 0, diff, SPAWN_CAST[4].1 + rng_range(0, 9) * 1_000)
                && let Some(v) = victim
            {
                cast(ctx, me, v, SPAWN_CAST[4].2, false);
            }
            if tick_slot_timer(me, 1, diff, SPAWN_CAST[5].1 + rng_range(0, 6) * 13_000)
                && let Some(v) = victim
            {
                cast(ctx, me, v, SPAWN_CAST[5].2, false);
            }
        }
        _ => {}
    }
}

/// C++ `npc_illidari_spawn` (`zone_shadowmoon_valley.cpp:1049-1170`).
pub(super) fn illidari_spawn(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.guid_slots[0] = ObjectGuid::EMPTY;
            st.set_flag(FLAG_SPAWN_TIMERS, false);
            (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (0, 0, 0);
        }),
        CH::SetGuidData if ctx.data_id == 1 && !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::JustDied => {
            let illidan = with_state(me, |st| st.guid_slots[0]);
            despawn_self(ctx, 0);
            if !illidan.is_empty() {
                illidan_decrement_live_count(illidan);
            }
        }
        CH::UpdateAi => illidari_spawn_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn torloth_handle_animation(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        let count = st.phase;
        let &(who, timer) = TORLOTH_ANIM.get(usize::from(count))?;
        if who == 1 && st.guid_slots[0].is_empty() {
            return None;
        }
        st.u32_slots[0] = timer;
        st.phase = count.saturating_add(1);
        Some((count, st.guid_slots[1]))
    });
    let Some((count, aggro_target)) = step else {
        return;
    };
    match count {
        0 => set_stand(ctx, me, UnitStandStateType::Kneel),
        3 => set_stand(ctx, me, UnitStandStateType::Stand),
        5 if !aggro_target.is_empty() => {
            start_attack(ctx, me, aggro_target);
            ctx.push_action(Act::Emote {
                target: me,
                emote_id: EMOTE_ONESHOT_POINT,
            });
        }
        6 if !aggro_target.is_empty() => {
            ctx.push_action(Act::RemoveUnitFlags {
                target: me,
                flags: UnitFlags::NON_ATTACKABLE.bits(),
            });
            note(
                ctx,
                "clear_unit_state",
                format!("target={me} state=UNIT_STATE_ROOT"),
            );
            if let Some(p) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.guid == aggro_target)
                .map(|a| a.position)
            {
                move_point(ctx, me, 0, Position::xyz(p.x, p.y, p.z));
            }
        }
        _ => {}
    }
}

fn torloth_update_ai(ctx: &mut Ctx) {
    let (me, diff) = (ctx.creature.guid, ctx.diff_ms);
    let run_anim = with_state(me, |st| {
        if !st.has_flag(FLAG_TORLOTH_INIT) {
            st.u32_slots[0] = 4_000;
            st.set_flag(FLAG_TORLOTH_INIT, true);
        }
        if st.u32_slots[0] > 0 {
            if st.u32_slots[0] <= diff {
                return true;
            }
            st.u32_slots[0] -= diff;
        }
        false
    });
    if run_anim {
        torloth_handle_animation(ctx);
    }
    let (anim_count, timers_ready, aggro_target) = with_state(me, |st| {
        if st.phase >= 6 && !st.has_flag(FLAG_TORLOTH_TIMERS) {
            (st.u32_slots[1], st.u32_slots[2], st.u32_slots[3]) =
                (SPAWN_CAST[6].0, SPAWN_CAST[7].0, SPAWN_CAST[8].0);
            st.set_flag(FLAG_TORLOTH_TIMERS, true);
        }
        (st.phase, st.has_flag(FLAG_TORLOTH_TIMERS), st.guid_slots[1])
    });
    if anim_count < 6 {
        ctx.push_action(Act::CombatStop { target: me });
        return;
    }
    if !timers_ready {
        return;
    }
    let victim = ctx
        .actor
        .as_ref()
        .map(|a| a.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| (!aggro_target.is_empty()).then_some(aggro_target));
    if tick_slot_timer(me, 1, diff, SPAWN_CAST[6].1 + rng_range(0, 9) * 1_000)
        && let Some(v) = victim
    {
        cast(ctx, me, v, SPAWN_CAST[6].2, false);
    }
    if tick_slot_timer(me, 2, diff, SPAWN_CAST[7].1 + rng_range(0, 4) * 1_000)
        && let Some(v) = victim
    {
        cast(ctx, me, v, SPAWN_CAST[7].2, false);
    }
    if tick_slot_timer(me, 3, diff, SPAWN_CAST[8].1 + rng_range(0, 6) * 1_000) {
        cast(ctx, me, me, SPAWN_CAST[8].2, false);
    }
}

/// C++ `npc_torloth_the_magnificent` (`zone_shadowmoon_valley.cpp:732-893`).
pub(super) fn torloth(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                (
                    st.u32_slots[0],
                    st.u32_slots[1],
                    st.u32_slots[2],
                    st.u32_slots[3],
                ) = (4_000, 0, 0, 0);
                st.phase = 0;
                (st.guid_slots[0], st.guid_slots[1]) = (ObjectGuid::EMPTY, ObjectGuid::EMPTY);
                st.set_flag(FLAG_TORLOTH_TIMERS, false);
                st.set_flag(FLAG_TORLOTH_INIT, true);
            });
            note(
                ctx,
                "add_unit_state",
                format!("target={me} state=UNIT_STATE_ROOT"),
            );
            ctx.push_action(Act::SetUnitFlags {
                target: me,
                flags: UnitFlags::NON_ATTACKABLE.bits(),
            });
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| match ctx.data_id {
                1 => st.guid_slots[0] = g,
                2 => st.guid_slots[1] = g,
                _ => {}
            });
        }
        CH::UpdateAi => torloth_update_ai(ctx),
        CH::JustDied => {
            let credit_player = ctx.actor.as_ref().and_then(|k| {
                if k.is_player {
                    Some(k.guid)
                } else if k.is_creature {
                    k.owner_guid.filter(|g| g.is_player())
                } else {
                    None
                }
            });
            if let Some(player) = credit_player {
                ctx.push_action(Act::AreaExploredOrEventHappens {
                    player,
                    quest_id: QUEST_BATTLE_OF_THE_CRIMSON_WATCH,
                });
            }
            let illidan = with_state(me, |st| st.guid_slots[0]);
            let _ = cleanup_state(me);
            if !illidan.is_empty() {
                ctx.push_action(Act::EnterEvadeMode { target: illidan });
                illidan_reset_state(illidan);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_shadowmoon_tuber_node` (`zone_shadowmoon_valley.cpp:1534-1576`).
pub(super) fn tuber_node(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::SetData if ctx.data_id == TYPE_BOAR && ctx.data_value == DATA_BOAR => {
            cast(ctx, me, me, SPELL_SHADOWMOON_TUBER, false);
            let mound = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    unit_entry(a) == GO_SHADOWMOON_TUBER_MOUND
                        && dist_3d(ctx.creature.position, a.position) <= 5.0
                })
                .map(|a| a.guid)
                .or_else(|| {
                    with_state(me, |st| {
                        (!st.guid_slots[1].is_empty()).then_some(st.guid_slots[1])
                    })
                });
            if let Some(go_guid) = mound {
                note(
                    ctx,
                    "set_go_loot_state",
                    format!("go={go_guid} loot_state={GO_LOOT_STATE_JUST_DEACTIVATED}"),
                );
                ctx.push_action(Act::DespawnGameObject {
                    go_guid,
                    delay_secs: 0,
                });
                despawn_self(ctx, 0);
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_WHISTLE => {
            let boar = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    a.is_creature
                        && unit_entry(a) == NPC_BOAR_ENTRY
                        && dist_3d(ctx.creature.position, a.position) <= 30.0
                })
                .map(|a| a.guid)
                .or_else(|| {
                    with_state(me, |st| {
                        (!st.guid_slots[0].is_empty()).then_some(st.guid_slots[0])
                    })
                });
            if let Some(boar_guid) = boar {
                ctx.push_action(Act::SetWalk {
                    target: boar_guid,
                    walk: false,
                });
                let p = ctx.creature.position;
                move_point(ctx, boar_guid, POINT_TUBER, Position::xyz(p.x, p.y, p.z));
            }
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx
                .actor
                .as_ref()
                .filter(|u| u.is_creature && unit_entry(u) == NPC_BOAR_ENTRY)
            {
                let (d, g) = (dist_3d(ctx.creature.position, a.position), a.guid);
                with_state(me, |st| {
                    if d <= 30.0 {
                        st.guid_slots[0] = g;
                    } else if st.guid_slots[0] == g {
                        st.guid_slots[0] = ObjectGuid::EMPTY;
                    }
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == NPC_BOAR_ENTRY {
                with_state(me, |st| st.guid_slots[0] = g);
            } else if ctx.data_id == 2 || g.entry() == GO_SHADOWMOON_TUBER_MOUND {
                with_state(me, |st| st.guid_slots[1] = g);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
