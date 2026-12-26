// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Kalimdor zone `WorldScript` ports from `TrinityCore` 3.4.3 (part 1):
//! - Shared helpers, `SCRIPT_NAMES_KALIMDOR` (`23` scripts), and `register_kalimdor`
//! - `zone_ashenvale.cpp` (`3`): `npc_ruul_snowhoof`, `npc_muglash`, `go_naga_brazier`
//! - `zone_mulgore.cpp` (`1`): `npc_eagle_spirit`
//! - `zone_thunder_bluff.cpp` (`1`): `npc_cairne_bloodhoof`

use wow_constants::object::TempSummonType;
use wow_constants::unit::{UnitFlags, UnitStandStateType};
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

/// Exact set of all `23` non-spell Kalimdor zone `ScriptName`s across all 11
/// `TrinityCore` 3.4.3 `Kalimdor/zone_*.cpp` files in exact `AddSC_*()` order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_KALIMDOR: &[&str] = &[
    "npc_ruul_snowhoof",
    "npc_muglash",
    "go_naga_brazier",
    "npc_draenei_survivor",
    "npc_engineer_spark_overgrind",
    "npc_injured_draenei",
    "npc_magwin",
    "npc_sironas",
    "npc_demolitionist_legoso",
    "npc_aged_dying_ancient_kodo",
    "npc_lazy_peon",
    "npc_mithaka",
    "npc_whisperwind_lasher",
    "npc_eagle_spirit",
    "go_crystalline_tear",
    "npc_anachronos_quest_trigger",
    "npc_anachronos_the_ancient",
    "npc_qiraj_war_spawn",
    "go_wind_stone",
    "npc_wizzlecrank_shredder",
    "npc_cairne_bloodhoof",
    "npc_ranshalla",
    "go_elune_fire",
];

// ---- Shared C++ gameplay constants ----
pub(super) const FACTION_ESCORTEE_A_NEUTRAL_PASSIVE: u32 = 10;
pub(super) const FACTION_MONSTER: u32 = 14;
pub(super) const FACTION_FRIENDLY: u32 = 35;
pub(super) const FACTION_ESCORTEE_N_NEUTRAL_PASSIVE: u32 = 113;
pub(super) const GOSSIP_SENDER_MAIN: u32 = 1;
const GOSSIP_SENDER_INFO: u32 = 3;
pub(super) const GOSSIP_ACTION_INFO_DEF: u32 = 1_000;
pub(super) const POINT_MOTION_TYPE: u32 = 8;
const EFFECT_MOTION_TYPE: u32 = 16;
const POINT_ID_ORIENTATION_ONLY: u32 = u32::MAX;
pub(super) const EMOTE_ONESHOT_NONE: u32 = 0;
pub(super) const EMOTE_ONESHOT_CHEER: u32 = 4;
pub(super) const EMOTE_ONESHOT_EXCLAMATION: u32 = 5;
pub(super) const EMOTE_ONESHOT_POINT: u32 = 25;
pub(super) const EMOTE_ONESHOT_LIFTOFF: u32 = 254;
pub(super) const SIZE_OF_GRIDS: f32 = 533.3333;

pub(super) fn pos4(c: (f32, f32, f32, f32)) -> Position {
    Position::new(c.0, c.1, c.2, c.3)
}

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

pub(super) fn move_point(ctx: &mut Ctx, target: ObjectGuid, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn face_pos(ctx: &mut Ctx, target: ObjectGuid, from: Position, toward: Position) {
    move_point(
        ctx,
        target,
        POINT_ID_ORIENTATION_ONLY,
        Position::new(from.x, from.y, from.z, from.angle_to(&toward)),
    );
}

pub(super) fn face_orient(ctx: &mut Ctx, target: ObjectGuid, from: Position, orient: f32) {
    move_point(
        ctx,
        target,
        POINT_ID_ORIENTATION_ONLY,
        Position::new(from.x, from.y, from.z, orient),
    );
}

pub(super) fn summon(
    ctx: &mut Ctx,
    summoner: ObjectGuid,
    entry: u32,
    position: Position,
    despawn_ms: u32,
    ty: TempSummonType,
) {
    ctx.push_action(Act::SummonCreature {
        summoner,
        entry,
        position,
        despawn_ms,
        summon_type: ty as u8,
    });
}

pub(super) fn set_stand(ctx: &mut Ctx, target: ObjectGuid, state: UnitStandStateType) {
    ctx.push_action(Act::SetStandState {
        target,
        stand_state: state as u8,
    });
}

pub(super) fn set_faction(ctx: &mut Ctx, target: ObjectGuid, faction_id: u32) {
    ctx.push_action(Act::SetFaction { target, faction_id });
}

pub(super) fn set_uflags(ctx: &mut Ctx, target: ObjectGuid, flags: UnitFlags) {
    ctx.push_action(Act::SetUnitFlags {
        target,
        flags: flags.bits(),
    });
}

pub(super) fn rem_uflags(ctx: &mut Ctx, target: ObjectGuid, flags: UnitFlags) {
    ctx.push_action(Act::RemoveUnitFlags {
        target,
        flags: flags.bits(),
    });
}

pub(super) fn set_nflags(ctx: &mut Ctx, target: ObjectGuid, flags: u32) {
    ctx.push_action(Act::SetNpcFlags { target, flags });
}

pub(super) fn rem_aura(ctx: &mut Ctx, target: ObjectGuid, spell_id: u32) {
    ctx.push_action(Act::remove_aura(target, spell_id, None));
}

pub(super) fn start_wp(ctx: &mut Ctx, target: ObjectGuid, path_id: u32) {
    ctx.push_action(Act::StartWaypoint {
        target,
        path_id,
        repeat: false,
    });
}

pub(super) fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}

pub(super) fn group_event(ctx: &mut Ctx, player: ObjectGuid, quest_id: u32) {
    ctx.push_action(Act::AreaExploredOrEventHappens { player, quest_id });
}

pub(super) fn kill_credit(ctx: &mut Ctx, player: ObjectGuid, creature_entry: u32) {
    ctx.push_action(Act::KillCredit {
        player,
        creature_entry,
    });
}

pub(super) fn emote(ctx: &mut Ctx, target: ObjectGuid, emote_id: u32) {
    ctx.push_action(Act::Emote { target, emote_id });
}

pub(super) fn do_action(ctx: &mut Ctx, target: ObjectGuid, action_id: i32) {
    ctx.push_action(Act::DoAction { target, action_id });
}

pub(super) fn note(ctx: &mut Ctx, tag: &'static str, detail: String) {
    ctx.push_action(Act::CustomNote { tag, detail });
}

pub(super) fn resolve_victim(ctx: &Ctx, fallback: ObjectGuid) -> Option<ObjectGuid> {
    ctx.actor
        .as_ref()
        .map(|a| a.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| (!fallback.is_empty()).then_some(fallback))
}

pub(super) fn resolve_entry_guid(
    ctx: &Ctx,
    expected_entry: u32,
    max_dist: f32,
    slot: ObjectGuid,
) -> Option<ObjectGuid> {
    if !ctx.data_guid.is_empty() && ctx.data_guid.entry() == expected_entry {
        return Some(ctx.data_guid);
    }
    if let Some(a) = &ctx.actor
        && (a.entry == expected_entry || a.guid.entry() == expected_entry)
        && dist_3d(ctx.creature.position, a.position) <= max_dist
    {
        return Some(a.guid);
    }
    (!slot.is_empty()).then_some(slot)
}

pub(super) fn link_go_creature(go: ObjectGuid, creature: ObjectGuid, pos: Position) {
    with_state(go, |st| {
        st.guid_slots[0] = creature;
        st.f32_slots = [pos.x, pos.y, pos.z, pos.orientation];
        st.set_flag(0, true);
    });
}

pub(super) fn resolve_linked_creature(
    ctx: &GoCtx,
    entry: u32,
    max_dist: f32,
) -> Option<ObjectGuid> {
    ctx.actor
        .as_ref()
        .filter(|a| {
            a.is_creature
                && (a.entry == entry || a.guid.entry() == entry)
                && dist_3d(ctx.position, a.position) <= max_dist
        })
        .map(|a| a.guid)
        .or_else(|| {
            with_state(ctx.go_guid, |st| {
                let g = st.guid_slots[0];
                if g.is_empty() {
                    return None;
                }
                let p = Position::xyz(st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]);
                (!st.has_flag(0) || dist_3d(ctx.position, p) <= max_dist).then_some(g)
            })
        })
}

// ============================================================================
// 1. zone_ashenvale.cpp: npc_ruul_snowhoof, npc_muglash, go_naga_brazier
// ============================================================================

const QUEST_FREEDOM_TO_RUUL: u32 = 6_482;
const GO_CAGE: u32 = 178_147;
const RUUL_SHAPECHANGE: u32 = 20_514;
const PATH_ESCORT_RUUL: u32 = 102_546;
const RUUL_WAVE_ENTRIES: [u32; 3] = [3_922, 3_921, 3_926];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const RUUL_SUMMONS: [(f32, f32, f32, f32); 6] = [
    (3449.218018, -587.825073, 174.978867, 4.714445),
    (3446.384521, -587.830872, 175.186279, 4.714445),
    (3444.218994, -587.835327, 175.380600, 4.714445),
    (3508.344482, -492.024261, 186.929031, 4.145029),
    (3506.265625, -490.531006, 186.740128, 4.239277),
    (3503.682373, -489.393799, 186.629684, 4.349232),
];

fn ruul_save_faction(me: ObjectGuid, fac: u32) {
    if fac != 0 && fac != FACTION_ESCORTEE_N_NEUTRAL_PASSIVE {
        with_state(me, |st| {
            if st.u32_slots[0] == 0 {
                st.u32_slots[0] = fac;
            }
        });
    }
}

fn ruul_waypoint(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (player, cage_slot, orig_fac) = with_state(me, |st| {
        (st.guid_slots[0], st.guid_slots[1], st.u32_slots[0])
    });
    if player.is_empty() {
        return;
    }
    match ctx.movement_point_id {
        0 => {
            set_stand(ctx, me, UnitStandStateType::Stand);
            if let Some(go_guid) = resolve_entry_guid(ctx, GO_CAGE, 20.0, cage_slot) {
                ctx.push_action(Act::SetGoState { go_guid, state: 0 });
            }
        }
        13 | 19 => {
            let base = if ctx.movement_point_id == 13 { 0 } else { 3 };
            for (i, entry) in RUUL_WAVE_ENTRIES.into_iter().enumerate() {
                summon(
                    ctx,
                    me,
                    entry,
                    pos4(RUUL_SUMMONS[base + i]),
                    60_000,
                    TempSummonType::DeadDespawn,
                );
            }
        }
        27 => {
            set_faction(ctx, me, if orig_fac == 0 { 80 } else { orig_fac });
            rem_aura(ctx, me, RUUL_SHAPECHANGE);
            talk(ctx, me, 0, Some(player));
            group_event(ctx, player, QUEST_FREEDOM_TO_RUUL);
            with_state(me, |st| st.guid_slots[0] = ObjectGuid::EMPTY);
        }
        _ => {}
    }
}

/// `TrinityCore` `npc_ruul_snowhoof` (`zone_ashenvale.cpp:63-144`).
fn npc_ruul_snowhoof(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => ruul_save_faction(me, ctx.creature.faction_id),
        CH::Reset => {
            ruul_save_faction(me, ctx.creature.faction_id);
            let cage_slot = with_state(me, |st| {
                st.guid_slots[0] = ObjectGuid::EMPTY;
                st.guid_slots[1]
            });
            if let Some(go_guid) = resolve_entry_guid(ctx, GO_CAGE, 20.0, cage_slot) {
                ctx.push_action(Act::SetGoState { go_guid, state: 1 });
            }
        }
        CH::JustReachedHome if !ctx.creature.has_aura(RUUL_SHAPECHANGE) => {
            cast(ctx, me, me, RUUL_SHAPECHANGE, true);
        }
        CH::JustSummoned => {
            if let Some(s) = &ctx.actor {
                start_attack(ctx, s.guid, me);
            }
        }
        CH::QuestAccept if ctx.quest_id == QUEST_FREEDOM_TO_RUUL => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                ruul_save_faction(me, ctx.creature.faction_id);
                with_state(me, |st| st.guid_slots[0] = p_guid);
                set_faction(ctx, me, FACTION_ESCORTEE_N_NEUTRAL_PASSIVE);
                start_wp(ctx, me, PATH_ESCORT_RUUL);
            }
        }
        CH::WaypointReached => ruul_waypoint(ctx),
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

const QUEST_VORSHA: u32 = 6_641;
const GO_NAGA_BRAZIER: u32 = 178_247;
const NPC_MUGLASH: u32 = 12_717;
const PATH_ESCORT_MUGLASH: u32 = 101_738;
const ACTION_MUGLASH_BRAZIER: i32 = 1;
const MUGLASH_WAVE1: [u32; 3] = [3_713, 3_717, 3_712];
const MUGLASH_WAVE2: [u32; 3] = [3_944, 3_711, 3_715];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const MUGLASH_COORDS: [(f32, f32, f32, f32); 7] = [
    (3603.504150, 1122.631104, 1.635, 0.0),
    (3589.293945, 1148.664063, 5.565, 0.0),
    (3609.925537, 1168.759521, -1.168, 0.0),
    (3609.925537, 1168.759521, -1.168, 0.0),
    (3645.652100, 1139.425415, 1.322, 0.0),
    (3583.602051, 1128.405762, 2.347, 0.0),
    (3633.056885, 1172.924072, -5.388, 0.0),
];

fn muglash_wave(ctx: &mut Ctx, wave_id: u8) {
    let me = ctx.creature.guid;
    let ty = TempSummonType::TimedDespawnOutOfCombat;
    match wave_id {
        1 | 2 => {
            let (entries, base) = if wave_id == 1 {
                (MUGLASH_WAVE1, 0)
            } else {
                (MUGLASH_WAVE2, 3)
            };
            for (i, entry) in entries.into_iter().enumerate() {
                summon(ctx, me, entry, pos4(MUGLASH_COORDS[base + i]), 60_000, ty);
            }
        }
        3 => summon(ctx, me, 12_940, pos4(MUGLASH_COORDS[6]), 60_000, ty),
        4 => {
            with_state(me, |st| st.set_flag(1, false));
            talk(ctx, me, 6, None);
            note(ctx, "escort_resume", format!("creature={me}"));
        }
        _ => {}
    }
}

fn muglash_waypoint(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (player, brazier_slot) = with_state(me, |st| (st.guid_slots[0], st.guid_slots[1]));
    if player.is_empty() {
        return;
    }
    match ctx.movement_point_id {
        0 => talk(ctx, me, 1, Some(player)),
        24 => {
            talk(ctx, me, 2, Some(player));
            if let Some(go) = resolve_entry_guid(ctx, GO_NAGA_BRAZIER, 10.0, brazier_slot) {
                note(ctx, "go_remove_flag", format!("go={go} flag=16"));
                with_state(me, |st| st.set_flag(1, true));
                link_go_creature(go, me, ctx.creature.position);
            }
        }
        25 => {
            talk(ctx, me, 7, None);
            group_event(ctx, player, QUEST_VORSHA);
        }
        26 => talk(ctx, me, 8, None),
        27 => talk(ctx, me, 9, None),
        _ => {}
    }
}

/// `TrinityCore` `npc_muglash` (`zone_ashenvale.cpp:193-340`).
fn npc_muglash(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.reset();
            st.u32_slots[0] = 10_000;
        }),
        CH::JustEngagedWith => {
            let (paused, player) = with_state(me, |st| (st.has_flag(1), st.guid_slots[0]));
            if paused && !player.is_empty() && rng_range(0, 1) != 0 {
                talk(ctx, me, 4, Some(player));
            }
        }
        CH::JustDied => {
            let (escorting, player) = with_state(me, |st| (st.has_flag(0), st.guid_slots[0]));
            if escorting && !player.is_empty() {
                ctx.push_action(Act::FailQuest {
                    player,
                    quest_id: QUEST_VORSHA,
                });
            }
        }
        CH::JustSummoned => {
            if let Some(s) = &ctx.actor {
                start_attack(ctx, s.guid, me);
            }
        }
        CH::QuestAccept if ctx.quest_id == QUEST_VORSHA => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                with_state(me, |st| {
                    st.reset();
                    st.u32_slots[0] = 10_000;
                    st.guid_slots[0] = p_guid;
                    st.set_flag(0, true);
                });
                talk(ctx, me, 0, None);
                set_faction(ctx, me, FACTION_ESCORTEE_N_NEUTRAL_PASSIVE);
                start_wp(ctx, me, PATH_ESCORT_MUGLASH);
            }
        }
        CH::WaypointReached => muglash_waypoint(ctx),
        CH::DoAction if ctx.action_id == ACTION_MUGLASH_BRAZIER => {
            with_state(me, |st| st.set_flag(2, true));
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::UpdateAi if !ctx.creature.in_combat => {
            let wave = with_state(me, |st| {
                if !st.has_flag(1) || !st.has_flag(2) {
                    return None;
                }
                if st.u32_slots[0] < ctx.diff_ms {
                    st.phase = st.phase.saturating_add(1);
                    st.u32_slots[0] = 10_000;
                    Some(st.phase)
                } else {
                    st.u32_slots[0] -= ctx.diff_ms;
                    None
                }
            });
            if let Some(w) = wave {
                muglash_wave(ctx, w);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// `TrinityCore` `go_naga_brazier` (`zone_ashenvale.cpp:342-372`).
fn go_naga_brazier(ctx: &mut GoCtx, hook: GH) {
    if hook != GH::OnGossipHello {
        return;
    }
    if let Some(m_guid) = resolve_linked_creature(ctx, NPC_MUGLASH, 10.0) {
        ctx.push_action(Act::Talk {
            speaker: m_guid,
            text_id: 3,
            target: None,
        });
        with_state(m_guid, |mst| mst.set_flag(2, true));
        ctx.push_action(Act::DoAction {
            target: m_guid,
            action_id: ACTION_MUGLASH_BRAZIER,
        });
        ctx.handled = false;
    } else {
        ctx.handled = true;
    }
}

// ============================================================================
// 2. zone_mulgore.cpp & zone_thunder_bluff.cpp
// ============================================================================

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const EAGLE_SPIRIT_PATH: [(f32, f32, f32); 7] = [
    (-2884.155, -71.08681, 242.0678),
    (-2720.592, -111.0035, 242.5955),
    (-2683.951, -382.9010, 231.1792),
    (-2619.148, -484.9288, 231.1792),
    (-2543.868, -525.3333, 231.1792),
    (-2465.321, -502.4896, 190.7347),
    (-2343.872, -401.8281, -8.320873),
];

/// `TrinityCore` `npc_eagle_spirit` (`zone_mulgore.cpp:44-75`).
fn npc_eagle_spirit(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::PassengerBoarded if ctx.apply => {
            for (idx, &(x, y, z)) in EAGLE_SPIRIT_PATH.iter().enumerate() {
                move_point(ctx, me, (idx + 1) as u32, Position::xyz(x, y, z));
            }
            cast(ctx, me, me, 69_324, false);
        }
        CH::MovementInform
            if ctx.movement_type == EFFECT_MOTION_TYPE
                && ctx.movement_point_id == EAGLE_SPIRIT_PATH.len() as u32 =>
        {
            cast(ctx, me, me, 50_630, false);
        }
        _ => {}
    }
}

fn cairne_update(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let (casts, fb) = with_state(me, |st| {
        if !st.has_flag(0) {
            st.set_flag(0, true);
            st.u32_slots[..5].copy_from_slice(&[30_000, 5_000, 10_000, 15_000, 10_000]);
        }
        let mut out = Vec::new();
        for (slot, sp, cd) in [
            (0usize, 16_636u32, 25_000u32),
            (4, 22_916, 20_000),
            (3, 23_931, 15_000),
            (2, 16_856, 15_000),
            (1, 16_044, 7_000),
        ] {
            if st.u32_slots[slot] <= ctx.diff_ms {
                out.push(sp);
                st.u32_slots[slot] = cd;
            } else {
                st.u32_slots[slot] -= ctx.diff_ms;
            }
        }
        (out, st.guid_slots[0])
    });
    if let Some(v) = resolve_victim(ctx, fb) {
        for sp in casts {
            cast(ctx, me, v, sp, false);
        }
    }
}

/// `TrinityCore` `npc_cairne_bloodhoof` (`zone_thunder_bluff.cpp:55-160`).
fn npc_cairne_bloodhoof(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => with_state(me, |st| {
            st.set_flag(0, true);
            st.u32_slots[..5].copy_from_slice(&[30_000, 5_000, 10_000, 15_000, 10_000]);
            st.guid_slots[0] = ObjectGuid::EMPTY;
        }),
        CH::JustEngagedWith => {
            if let Some(v) = ctx.actor.as_ref().map(|a| a.guid) {
                with_state(me, |st| st.guid_slots[0] = v);
            }
            ctx.push_action(Act::PlaySound {
                source: me,
                sound_id: 5_884,
                target_player: None,
            });
        }
        CH::UpdateAi => cairne_update(ctx),
        CH::GossipHello => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                if p.has_active_quest(925) {
                    ctx.push_action(Act::AddGossipItem {
                        player: p_guid,
                        icon: 0,
                        text: "menu:5851:0".to_owned(),
                        sender: GOSSIP_SENDER_MAIN,
                        action: GOSSIP_SENDER_INFO,
                    });
                }
                ctx.push_action(Act::SendGossipMenu {
                    player: p_guid,
                    text_id: 7_013,
                    sender: me,
                });
            }
            ctx.handled = true;
        }
        CH::GossipSelect => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player)
                && ctx.gossip_action == GOSSIP_SENDER_INFO
            {
                let p_guid = p.guid;
                cast(ctx, p_guid, p_guid, 23_123, false);
                ctx.push_action(Act::SendGossipMenu {
                    player: p_guid,
                    text_id: 7_014,
                    sender: me,
                });
            }
            ctx.handled = true;
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `23` non-spell Kalimdor zone world scripts into `reg`.
pub(crate) fn register_kalimdor(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipHello as Gh, GossipSelect as Gs,
        JustAppeared as Ja, JustDied as Jd, JustEngagedWith as Je, JustReachedHome as Jrh,
        JustSummoned as Js, MovementInform as Mi, PassengerBoarded as Pb, QuestAccept as Qa,
        Reset as Rs, SetGuidData as Sg, UpdateAi as Ua, WaypointReached as Wr,
    };
    reg.register_creature_script(
        "npc_ruul_snowhoof",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Jrh, Js, Qa, Wr, Sg, Cr], npc_ruul_snowhoof),
    );
    reg.register_creature_script(
        "npc_muglash",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Je, Jd, Js, Qa, Wr, Da, Sg, Ua, Cr], npc_muglash),
    );
    reg.register_gameobject_script(
        "go_naga_brazier",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello], go_naga_brazier),
    );
    reg.register_creature_script(
        "npc_eagle_spirit",
        CreatureScriptHandlerLikeCpp::new(&[Pb, Mi], npc_eagle_spirit),
    );
    reg.register_creature_script(
        "npc_cairne_bloodhoof",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Je, Ua, Gh, Gs, Cr], npc_cairne_bloodhoof),
    );
    super::kalimdor_2::register_kalimdor_2(reg);
    super::kalimdor_3::register_kalimdor_3(reg);
    super::kalimdor_4::register_kalimdor_4(reg);
    super::kalimdor_5::register_kalimdor_5(reg);
}
