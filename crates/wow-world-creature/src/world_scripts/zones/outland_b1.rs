// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Outland Zone World Scripts (Shard D / `outland_b`, part 1):
//! - Shared helpers and unified registration for all `15` non-spell scripts
//!   across `zone_netherstorm.cpp`, `zone_shadowmoon_valley.cpp`, and
//!   `zone_terokkar_forest.cpp` in exact `AddSC_*` registration order.
//! - `zone_netherstorm.cpp` (`3`): `npc_commander_dawnforge`,
//!   `at_commander_dawnforge`, `npc_phase_hunter`.
//! - `zone_terokkar_forest.cpp` (`1`): `npc_unkor_the_ruthless`.

use std::f32::consts::TAU;

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_rng_u32_like_cpp as rng_u32,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp,
    AreaTriggerScriptHandlerLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp, GameObjectHookKindLikeCpp as GH,
    GameObjectScriptHandlerLikeCpp, WorldScriptUnitSnapLikeCpp,
};

use super::outland_b2 as b2;
use super::outland_b3 as b3;

/// Exact set of all `15` non-spell Outland Shard D `ScriptName`s across
/// `zone_netherstorm.cpp` (`3`), `zone_shadowmoon_valley.cpp` (`11`), and
/// `zone_terokkar_forest.cpp` (`1`) in exact C++ constructor registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_OUTLAND_B: &[&str] = &[
    "npc_commander_dawnforge",
    "at_commander_dawnforge",
    "npc_phase_hunter",
    "npc_invis_infernal_caster",
    "npc_infernal_attacker",
    "npc_mature_netherwing_drake",
    "npc_enslaved_netherwing_drake",
    "npc_earthmender_wilda",
    "npc_lord_illidan_stormrage",
    "go_crystal_prison",
    "npc_illidari_spawn",
    "npc_torloth_the_magnificent",
    "npc_enraged_spirit",
    "npc_shadowmoon_tuber_node",
    "npc_unkor_the_ruthless",
];

pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const POINT_ID_ORIENTATION_ONLY: u32 = u32::MAX;
pub(super) const FACTION_FRIENDLY: u32 = 35;

// ---- Netherstorm: Dawnforge (`zone_netherstorm.cpp:42-333`) ----
const QUEST_INFO_GATHERING: u32 = 10_198;
const SPELL_SUNFURY_DISGUISE: u32 = 34_603;
const NPC_ARCANIST_ARDONIS: u32 = 19_830;
const NPC_COMMANDER_DAWNFORGE: u32 = 19_831;
const NPC_PATHALEON_IMAGE: u32 = 21_504;
const ACTION_DAWNFORGE_START: i32 = 1;
const FLAG_DF_EVENT: u8 = 0;
const FLAG_DF_ARDONIS_POS: u8 = 1;

// ---- Netherstorm: Phase Hunter (`zone_netherstorm.cpp:339-459`) ----
const QUEST_RECHARGING_THE_BATTERIES: u32 = 10_190;
const NPC_PHASE_HUNTER_ENTRY: u32 = 18_879;
const NPC_DRAINED_PHASE_HUNTER_ENTRY: u32 = 19_595;
const EMOTE_WEAK: u8 = 0;
const SPELL_RECHARGING_BATTERY: u32 = 34_219;
const SPELL_PHASE_SLIP: u32 = 36_574;
const SPELL_MANA_BURN: u32 = 13_321;
const SPELL_MATERIALIZE: u32 = 34_804;
const FLAG_PH_WEAK: u8 = 0;
const FLAG_PH_MATERIALIZE: u8 = 1;
const FLAG_PH_DRAINED: u8 = 2;
const FLAG_PH_INIT: u8 = 3;
const FLAG_PH_SLOWED_OR_ROOTED: u8 = 4;
const DATA_PH_SLOW_ROOT_STATE: u32 = 1;
const SLOW_OR_ROOT_AURAS: [u32; 8] = [116, 122, 339, 1_715, 3_409, 3_600, 5_116, 45_524];

// ---- Terokkar Forest: Unkor (`zone_terokkar_forest.cpp:30-147`) ----
const SAY_SUBMIT: u8 = 0;
const REQUIRED_KILL_COUNT: u32 = 10;
const SPELL_PULVERIZE: u32 = 2_676;
const QUEST_DONTKILLTHEFATONE: u32 = 9_889;
const NPC_BOULDERFIST_INVADER: u32 = 18_260;
const FACTION_OGRE: u32 = 45;
const FLAG_UNKOR_CAN_DO_QUEST: u8 = 0;
const FLAG_UNKOR_INIT: u8 = 1;

pub(super) fn cast(ctx: &mut Ctx, caster: ObjectGuid, target: ObjectGuid, sp: u32, trig: bool) {
    ctx.push_action(Act::cast_spell(caster, target, sp, trig));
}

pub(super) fn talk(ctx: &mut Ctx, speaker: ObjectGuid, text_id: u8, target: Option<ObjectGuid>) {
    ctx.push_action(Act::Talk {
        speaker,
        text_id,
        target,
    });
}

pub(super) fn despawn_self(ctx: &mut Ctx, delay_ms: u32) {
    let me = ctx.creature.guid;
    ctx.push_action(Act::DespawnSelf { delay_ms });
    let _ = cleanup_state(me);
}

pub(super) fn move_point(ctx: &mut Ctx, target: ObjectGuid, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}

pub(super) fn set_faction(ctx: &mut Ctx, target: ObjectGuid, faction_id: u32) {
    ctx.push_action(Act::SetFaction { target, faction_id });
}

pub(super) fn set_stand(ctx: &mut Ctx, target: ObjectGuid, state: UnitStandStateType) {
    ctx.push_action(Act::SetStandState {
        target,
        stand_state: state as u8,
    });
}

pub(super) fn set_display(ctx: &mut Ctx, target: ObjectGuid, display_id: u32) {
    ctx.push_action(Act::SetDisplayId { target, display_id });
}

pub(super) fn note(ctx: &mut Ctx, tag: &'static str, detail: String) {
    ctx.push_action(Act::CustomNote { tag, detail });
}

pub(super) fn summon(
    ctx: &mut Ctx,
    entry: u32,
    position: Position,
    despawn_ms: u32,
    summon_type: TempSummonType,
) {
    ctx.push_action(Act::SummonCreature {
        summoner: ctx.creature.guid,
        entry,
        position,
        despawn_ms,
        summon_type: summon_type as u8,
    });
}

pub(super) fn quest_event(ctx: &mut Ctx, player: ObjectGuid, quest_id: u32) {
    ctx.push_action(Act::AreaExploredOrEventHappens { player, quest_id });
}

pub(super) fn tick_slot_timer(me: ObjectGuid, slot: usize, diff_ms: u32, next_ms: u32) -> bool {
    with_state(me, |st| {
        if st.u32_slots[slot] <= diff_ms {
            st.u32_slots[slot] = next_ms;
            true
        } else {
            st.u32_slots[slot] -= diff_ms;
            false
        }
    })
}

pub(super) fn cache_pos(st: &mut EntityState, pos: Position, flag: u8) {
    (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]) = (pos.x, pos.y, pos.z);
    st.set_flag(flag, true);
}

pub(super) fn read_pos(st: &EntityState, flag: u8) -> Option<Position> {
    st.has_flag(flag)
        .then(|| Position::xyz(st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]))
}

pub(super) fn unit_entry(snap: &WorldScriptUnitSnapLikeCpp) -> u32 {
    if snap.entry == 0 {
        snap.guid.entry()
    } else {
        snap.entry
    }
}

pub(super) fn position_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn health_below_pct(health: u64, max_health: u64, pct: u32) -> bool {
    max_health > 0 && health.saturating_mul(100) < max_health.saturating_mul(u64::from(pct))
}

pub(super) fn health_at_or_below_pct(health: u64, max_health: u64, pct: u32) -> bool {
    max_health > 0 && health.saturating_mul(100) <= max_health.saturating_mul(u64::from(pct))
}

pub(super) fn random_near_pos(origin: Position, max_radius: f32) -> Position {
    let frac = (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32;
    let angle = (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32 * TAU;
    let dist = frac * max_radius;
    Position::new(
        origin.x + dist * angle.cos(),
        origin.y + dist * angle.sin(),
        origin.z,
        origin.orientation,
    )
}

#[allow(clippy::excessive_precision)]
fn pathaleon_spawn_pos() -> Position {
    Position::new(2325.8516, 2799.5347, 133.08423, 6.038996)
}

fn dawnforge_reset_state(me: ObjectGuid) {
    with_state(me, |st| {
        (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2]) =
            (ObjectGuid::EMPTY, ObjectGuid::EMPTY, ObjectGuid::EMPTY);
        (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (1, 0, 4_000);
        st.set_flag(FLAG_DF_EVENT, false);
    });
}

fn dawnforge_face_pair(
    df: (ObjectGuid, Position),
    ard: (ObjectGuid, Option<Position>),
    target_override: Option<Position>,
    stand: UnitStandStateType,
    actions: &mut Vec<Act>,
) {
    let (me, me_pos) = df;
    let (ardonis, ardonis_pos) = ard;
    if ardonis.is_empty() {
        return;
    }
    let mut face = |target: ObjectGuid, from: Position, toward: Position| {
        actions.push(Act::MovePoint {
            target,
            point_id: POINT_ID_ORIENTATION_ONLY,
            destination: position_facing(from, toward),
        });
    };
    if let Some(t_pos) = target_override {
        face(me, me_pos, t_pos);
        if let Some(a_pos) = ardonis_pos {
            face(ardonis, a_pos, t_pos);
        }
    } else if let Some(a_pos) = ardonis_pos {
        face(me, me_pos, a_pos);
        face(ardonis, a_pos, me_pos);
    }
    for target in [me, ardonis] {
        actions.push(Act::SetStandState {
            target,
            stand_state: stand as u8,
        });
    }
}

fn dawnforge_try_start(
    df_guid: ObjectGuid,
    df_pos: Position,
    player_guid: ObjectGuid,
    ardonis_hint: Option<(ObjectGuid, Position)>,
    actions: &mut Vec<Act>,
) -> bool {
    let started = with_state(df_guid, |st| {
        if st.has_flag(FLAG_DF_EVENT) {
            return None;
        }
        let (ag, ap) = if let Some((g, p)) = ardonis_hint {
            st.guid_slots[3] = g;
            cache_pos(st, p, FLAG_DF_ARDONIS_POS);
            (g, Some(p))
        } else if st.guid_slots[3].is_empty() {
            return None;
        } else {
            (st.guid_slots[3], read_pos(st, FLAG_DF_ARDONIS_POS))
        };
        (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2]) =
            (player_guid, ag, ObjectGuid::EMPTY);
        (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (1, 0, 4_000);
        st.set_flag(FLAG_DF_EVENT, true);
        Some((ag, ap))
    });
    let Some((ag, ap)) = started else {
        return false;
    };
    let stand = UnitStandStateType::Stand;
    dawnforge_face_pair((df_guid, df_pos), (ag, ap), None, stand, actions);
    true
}

fn dawnforge_step(
    ctx: &mut Ctx,
    phase: u32,
    sub: u32,
    guids: (ObjectGuid, ObjectGuid, ObjectGuid),
    ardonis_pos: Option<Position>,
) {
    let (player, ardonis, pathaleon) = guids;
    let me = ctx.creature.guid;
    let adv = |p: u32, s: u32, t: u32| {
        with_state(me, |st| {
            (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (p, s, t);
        });
    };
    let simple = match (phase, sub) {
        (1, _) => Some((me, 0u8, 2, sub, 16_000)),
        (2, _) => Some((ardonis, 0, 3, sub, 16_000)),
        (3, _) => Some((me, 1, 4, sub, 16_000)),
        (5, _) => Some((pathaleon, 0, 6, sub, 6_000)),
        (6, 1) => Some((me, 2, 7, 0, 8_000)),
        (7, 0) => Some((pathaleon, 1, 7, 1, 12_000)),
        (7, 1) => Some((pathaleon, 2, 7, 2, 16_000)),
        (7, 2) => Some((pathaleon, 3, 8, 0, 10_000)),
        _ => None,
    };
    if let Some((speaker, text_id, np, ns, nt)) = simple {
        talk(ctx, speaker, text_id, None);
        adv(np, ns, nt);
        return;
    }
    let mp = ctx.creature.position;
    match (phase, sub) {
        (4, _) => {
            let p = pathaleon_spawn_pos();
            summon(
                ctx,
                NPC_PATHALEON_IMAGE,
                p,
                90_000,
                TempSummonType::TimedDespawn,
            );
            adv(5, sub, 500);
        }
        (6, 0) => {
            if !pathaleon.is_empty() {
                let (p, k) = (Some(pathaleon_spawn_pos()), UnitStandStateType::Kneel);
                dawnforge_face_pair((me, mp), (ardonis, ardonis_pos), p, k, &mut ctx.actions);
            }
            adv(6, 1, 8_000);
        }
        (8, _) => {
            talk(ctx, me, 3, None);
            talk(ctx, ardonis, 1, None);
            adv(9, sub, 4_000);
        }
        (9, _) => {
            let s = UnitStandStateType::Stand;
            dawnforge_face_pair((me, mp), (ardonis, ardonis_pos), None, s, &mut ctx.actions);
            note(
                ctx,
                "set_visible",
                format!("target={pathaleon} visible=false"),
            );
            adv(10, 0, 3_000);
        }
        (10, _) => {
            talk(ctx, me, 4, None);
            quest_event(ctx, player, QUEST_INFO_GATHERING);
            dawnforge_reset_state(me);
        }
        _ => {}
    }
}

fn npc_commander_dawnforge_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        if !st.has_flag(FLAG_DF_EVENT) {
            return None;
        }
        if st.u32_slots[2] >= ctx.diff_ms {
            st.u32_slots[2] -= ctx.diff_ms;
            return None;
        }
        Some((
            st.u32_slots[0],
            st.u32_slots[1],
            (st.guid_slots[0], st.guid_slots[1], st.guid_slots[2]),
            read_pos(st, FLAG_DF_ARDONIS_POS),
        ))
    });
    let Some((phase, sub, (player, ardonis, pathaleon), ap)) = step else {
        return;
    };
    if ardonis.is_empty() || player.is_empty() || (phase > 4 && pathaleon.is_empty()) {
        dawnforge_reset_state(me);
        return;
    }
    dawnforge_step(ctx, phase, sub, (player, ardonis, pathaleon), ap);
}

/// C++ `npc_commander_dawnforge` (`zone_netherstorm.cpp:70-309`).
fn npc_commander_dawnforge(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => dawnforge_reset_state(me),
        CH::JustSummoned => {
            if let Some(s) = &ctx.actor {
                let g = s.guid;
                with_state(me, |st| st.guid_slots[2] = g);
            }
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = &ctx.actor
                && a.is_creature
                && a.is_alive
                && unit_entry(a) == NPC_ARCANIST_ARDONIS
                && dist_3d(ctx.creature.position, a.position) <= 10.0
            {
                let (ag, ap) = (a.guid, a.position);
                with_state(me, |st| {
                    st.guid_slots[3] = ag;
                    cache_pos(st, ap, FLAG_DF_ARDONIS_POS);
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == NPC_ARCANIST_ARDONIS {
                let ap = ctx
                    .actor
                    .as_ref()
                    .filter(|a| a.guid == g)
                    .map(|a| a.position);
                with_state(me, |st| {
                    st.guid_slots[3] = g;
                    if let Some(p) = ap {
                        cache_pos(st, p, FLAG_DF_ARDONIS_POS);
                    }
                });
            } else if ctx.data_id == 2 || g.entry() == NPC_PATHALEON_IMAGE {
                with_state(me, |st| st.guid_slots[2] = g);
            }
        }
        CH::DoAction if ctx.action_id == ACTION_DAWNFORGE_START => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let (pg, mp) = (p.guid, ctx.creature.position);
                let _ = dawnforge_try_start(me, mp, pg, None, &mut ctx.actions);
            }
        }
        CH::UpdateAi => npc_commander_dawnforge_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn nearest_alive_creature<'a>(
    units: impl Iterator<Item = &'a WorldScriptUnitSnapLikeCpp>,
    origin: Position,
    entry: u32,
    max_dist: f32,
) -> Option<(ObjectGuid, Position)> {
    units
        .filter(|u| u.is_creature && u.is_alive && unit_entry(u) == entry)
        .filter_map(|u| {
            let d = dist_3d(origin, u.position);
            (d <= max_dist).then_some((u.guid, u.position, d))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(g, p, _)| (g, p))
}

/// C++ `at_commander_dawnforge` (`zone_netherstorm.cpp:311-333`).
fn at_commander_dawnforge(ctx: &mut AreaTriggerScriptCtxLikeCpp, hook: AtH) {
    ctx.handled = false;
    if hook != AtH::OnTrigger || !ctx.entered {
        return;
    }
    let Some(player) = ctx.unit.as_ref().filter(|u| {
        u.is_player
            && u.has_aura(SPELL_SUNFURY_DISGUISE)
            && u.is_alive
            && u.has_active_quest(QUEST_INFO_GATHERING)
    }) else {
        return;
    };
    let (p_guid, p_pos) = (player.guid, player.position);
    let Some((df_guid, df_pos)) = nearest_alive_creature(
        ctx.inside_units.iter().chain(ctx.caster.iter()),
        p_pos,
        NPC_COMMANDER_DAWNFORGE,
        30.0,
    ) else {
        return;
    };
    let ard = nearest_alive_creature(ctx.inside_units.iter(), df_pos, NPC_ARCANIST_ARDONIS, 10.0);
    ctx.handled = dawnforge_try_start(df_guid, df_pos, p_guid, ard, &mut ctx.actions);
}

fn phase_hunter_update_combat(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let due = with_state(me, |st| {
        if st.u32_slots[1] <= ctx.diff_ms {
            true
        } else {
            st.u32_slots[1] -= ctx.diff_ms;
            false
        }
    });
    if due {
        let mana_target = ctx
            .actor
            .as_ref()
            .filter(|a| a.is_alive && (!a.is_player || !matches!(a.class_id, 1 | 4 | 6)))
            .map(|a| a.guid);
        if let Some(victim) = mana_target {
            cast(ctx, me, victim, SPELL_MANA_BURN, false);
            with_state(me, |st| st.u32_slots[1] = rng_range(8_000, 18_000));
        } else {
            with_state(me, |st| st.u32_slots[1] = 3_500);
        }
    }
    let (player_guid, weak_pct, weak, drained) = with_state(me, |st| {
        (
            st.guid_slots[0],
            st.u32_slots[0],
            st.has_flag(FLAG_PH_WEAK),
            st.has_flag(FLAG_PH_DRAINED),
        )
    });
    let Some((p_guid, has_quest)) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player && !player_guid.is_empty() && a.guid == player_guid)
        .map(|p| (p.guid, p.has_active_quest(QUEST_RECHARGING_THE_BATTERIES)))
    else {
        return;
    };
    let mut is_weak = weak;
    if !is_weak
        && health_below_pct(ctx.creature.health, ctx.creature.max_health, weak_pct)
        && has_quest
    {
        talk(ctx, me, EMOTE_WEAK, None);
        with_state(me, |st| st.set_flag(FLAG_PH_WEAK, true));
        is_weak = true;
    }
    if is_weak && !drained && ctx.creature.has_aura(SPELL_RECHARGING_BATTERY) {
        let pct = f32::from((ctx.creature.health_pct() as u8).min(100));
        with_state(me, |st| st.set_flag(FLAG_PH_DRAINED, true));
        let e = NPC_DRAINED_PHASE_HUNTER_ENTRY;
        note(ctx, "update_entry", format!("target={me} entry={e}"));
        ctx.push_action(Act::SetHpPct { target: me, pct });
        start_attack(ctx, me, p_guid);
    }
}

/// C++ `npc_phase_hunter` (`zone_netherstorm.cpp:356-459`).
fn npc_phase_hunter(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.flag_bits = 1u64 << u32::from(FLAG_PH_INIT);
                st.u32_slots[0] = 25 + rng_range(0, 15);
                st.guid_slots[0] = ObjectGuid::EMPTY;
                st.u32_slots[1] = 5_000 + rng_range(0, 2) * 1_000;
            });
            if unit_entry(&ctx.creature) == NPC_DRAINED_PHASE_HUNTER_ENTRY {
                let e = NPC_PHASE_HUNTER_ENTRY;
                note(ctx, "update_entry", format!("target={me} entry={e}"));
            }
        }
        CH::JustEngagedWith => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let pg = p.guid;
                with_state(me, |st| st.guid_slots[0] = pg);
            }
        }
        CH::SetData if ctx.data_id == DATA_PH_SLOW_ROOT_STATE => {
            let active = ctx.data_value != 0;
            with_state(me, |st| st.set_flag(FLAG_PH_SLOWED_OR_ROOTED, active));
        }
        CH::UpdateAi => {
            let (mat, manual_slow) = with_state(me, |st| {
                if !st.has_flag(FLAG_PH_INIT) {
                    (st.u32_slots[0], st.u32_slots[1]) = (25, 5_000);
                    st.set_flag(FLAG_PH_INIT, true);
                }
                let need_mat = !st.has_flag(FLAG_PH_MATERIALIZE);
                st.set_flag(FLAG_PH_MATERIALIZE, true);
                let slow = st.has_flag(FLAG_PH_SLOWED_OR_ROOTED);
                st.set_flag(FLAG_PH_SLOWED_OR_ROOTED, false);
                (need_mat, slow)
            });
            if mat {
                cast(ctx, me, me, SPELL_MATERIALIZE, false);
            }
            if manual_slow || SLOW_OR_ROOT_AURAS.iter().any(|&s| ctx.creature.has_aura(s)) {
                cast(ctx, me, me, SPELL_PHASE_SLIP, false);
            }
            if ctx.creature.in_combat {
                phase_hunter_update_combat(ctx);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn unkor_reset_slots(me: ObjectGuid) {
    with_state(me, |st| {
        st.set_flag(FLAG_UNKOR_CAN_DO_QUEST, false);
        st.set_flag(FLAG_UNKOR_INIT, true);
        (st.u32_slots[0], st.u32_slots[1]) = (0, 3_000);
    });
}

fn unkor_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (can_do, timer) = with_state(me, |st| {
        if !st.has_flag(FLAG_UNKOR_INIT) {
            st.u32_slots[1] = 3_000;
            st.set_flag(FLAG_UNKOR_INIT, true);
        }
        (st.has_flag(FLAG_UNKOR_CAN_DO_QUEST), st.u32_slots[0])
    });
    if can_do {
        if timer == 0 {
            talk(ctx, me, SAY_SUBMIT, None);
            set_faction(ctx, me, FACTION_FRIENDLY);
            set_stand(ctx, me, UnitStandStateType::Sit);
            for &aura_id in &ctx.creature.active_aura_spell_ids {
                ctx.actions.push(Act::remove_aura(me, aura_id, None));
            }
            note(ctx, "remove_all_auras", format!("target={me}"));
            ctx.push_action(Act::CombatStop { target: me });
            with_state(me, |st| st.u32_slots[0] = 60_000);
        } else if timer <= ctx.diff_ms {
            ctx.push_action(Act::EnterEvadeMode { target: me });
            unkor_reset_slots(me);
            return;
        } else {
            with_state(me, |st| st.u32_slots[0] -= ctx.diff_ms);
        }
    }
    if !ctx.creature.in_combat {
        return;
    }
    if tick_slot_timer(me, 1, ctx.diff_ms, 9_000) {
        cast(ctx, me, me, SPELL_PULVERIZE, false);
    }
}

/// C++ `npc_unkor_the_ruthless` (`zone_terokkar_forest.cpp:39-147`).
fn npc_unkor_the_ruthless(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            unkor_reset_slots(me);
            set_stand(ctx, me, UnitStandStateType::Stand);
            set_faction(ctx, me, FACTION_OGRE);
        }
        CH::SetData if ctx.data_id == NPC_BOULDERFIST_INVADER => {
            let val = ctx.data_value;
            with_state(me, |st| st.u32_slots[2] = val);
        }
        CH::DamageTaken => {
            let Some((p_guid, has_quest)) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|p| (p.guid, p.has_active_quest(QUEST_DONTKILLTHEFATONE)))
            else {
                return;
            };
            let rem = ctx.creature.health.saturating_sub(u64::from(ctx.damage));
            if !health_below_pct(rem, ctx.creature.max_health, 30) {
                return;
            }
            let kills = if ctx.data_id == NPC_BOULDERFIST_INVADER {
                ctx.data_value
            } else {
                with_state(me, |st| st.u32_slots[2])
            };
            if has_quest && kills == REQUIRED_KILL_COUNT {
                quest_event(ctx, p_guid, QUEST_DONTKILLTHEFATONE);
                with_state(me, |st| st.set_flag(FLAG_UNKOR_CAN_DO_QUEST, true));
            }
        }
        CH::UpdateAi => unkor_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `15` non-spell Outland Shard D scripts across
/// `zone_netherstorm.cpp`, `zone_shadowmoon_valley.cpp`, and
/// `zone_terokkar_forest.cpp` in exact C++ registration order.
pub(crate) fn register_outland_b(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as C, DamageTaken as T, DoAction as A, IsSummonedBy as I, JustAppeared as J,
        JustDied as K, JustEngagedWith as E, JustSummoned as S, MoveInLineOfSight as L,
        MovementInform as M, QuestAccept as Q, Reset as R, SetData as D, SetGuidData as G,
        SpellHit as H, UpdateAi as U, WaypointReached as W,
    };
    macro_rules! cr {
        ($n:expr => $f:expr; $($h:ident)+) => {
            reg.register_creature_script($n, CreatureScriptHandlerLikeCpp::new(&[$($h),+], $f));
        };
    }
    cr!("npc_commander_dawnforge" => npc_commander_dawnforge; R S L G A U C);
    cr!("npc_phase_hunter" => npc_phase_hunter; R E D U C);
    cr!("npc_invis_infernal_caster" => b2::invis_infernal; R S D G U C);
    cr!("npc_infernal_attacker" => b2::infernal_attacker; R I K H C);
    cr!("npc_mature_netherwing_drake" => b2::mature_drake; R H M G U C);
    cr!("npc_enslaved_netherwing_drake" => b2::enslaved_drake; R L G H M U C);
    cr!("npc_earthmender_wilda" => b2::wilda; R Q W S E U C);
    cr!("npc_lord_illidan_stormrage" => b3::illidan; J R S G A U C);
    cr!("npc_illidari_spawn" => b3::illidari_spawn; R G K U C);
    cr!("npc_torloth_the_magnificent" => b3::torloth; R G U K C);
    cr!("npc_enraged_spirit" => b2::enraged_spirit; R E L G U K S C);
    cr!("npc_shadowmoon_tuber_node" => b3::tuber_node; D G L H C);
    cr!("npc_unkor_the_ruthless" => npc_unkor_the_ruthless; R D T U C);
    reg.register_areatrigger_script(
        "at_commander_dawnforge",
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], at_commander_dawnforge),
    );
    reg.register_gameobject_script(
        "go_crystal_prison",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnQuestAccept], b3::crystal_prison),
    );
}
