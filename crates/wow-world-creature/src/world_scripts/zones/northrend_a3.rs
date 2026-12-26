// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 3 of 6):
//! `zone_borean_tundra.cpp` Quest 12019 Last Rites (`4`):
//! - `npc_thassarian`
//! - `npc_general_arlos`
//! - `npc_leryssa`
//! - `npc_counselor_talbot`

use wow_constants::object::TempSummonType;
use wow_constants::shared::FactionTemplates;
use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_a1::{
    POINT_ID_FACING, REACT_AGGRESSIVE, REACT_PASSIVE, cast, despawn_self, despawn_target, emote,
    move_point, note, path_id, pos_facing, remove_unit_flags, set_faction, set_npc_flags,
    set_react, set_stand, set_unit_flags, set_walk, start_attack, summon, talk, unit_entry,
};

const FACTION_VALANAR_COMBAT: u32 = 1_988;
const FACTION_UNDEAD_SCOURGE: u32 = FactionTemplates::UndeadScourge as u32;
const NPC_IMAGE_LICH_KING: u32 = 26_203;
const NPC_COUNSELOR_TALBOT: u32 = 25_301;
const NPC_PRINCE_VALANAR: u32 = 28_189;
const NPC_GENERAL_ARLOS: u32 = 25_250;
const NPC_LERYSSA: u32 = 25_251;
const SPELL_STUN: u32 = 46_957;
const PATH_THASSARIAN: u32 = 8_104_240;
const PATH_ARTHAS: u32 = 8_104_248;
const PATH_TALBOT: u32 = 8_104_256;
const PATH_ARLOS: u32 = 8_104_264;
const PATH_LERYSSA: u32 = 8_104_272;
const EMOTE_ONESHOT_POINT: u32 = 25;
const EMOTE_STATE_NONE: u32 = 30;
const EMOTE_STATE_READY1H: u32 = 333;

const FLAG_THASS_STARTED: u8 = 0;
const FLAG_THASS_PRE_FIGHT_COMPLETE: u8 = 1;
const FLAG_THASS_ARLOS_IN_POS: u8 = 2;
const FLAG_THASS_LERYSSA_IN_POS: u8 = 3;
const FLAG_THASS_TALBOT_DIED: u8 = 4;

const ACTION_ARLOS_IN_POS: i32 = 1;
const ACTION_LERYSSA_IN_POS: i32 = 2;
const ACTION_TALBOT_JUST_DIED: i32 = 3;

const AREA_LAST_RITES: u32 = 4_128;
const EV_TALBOT_DEFLECTION: u32 = 1;
const EV_TALBOT_SOUL_BLAST: u32 = 2;
const EV_TALBOT_VAMPIRIC_BOLT: u32 = 3;
const SPELL_DEFLECTION: u32 = 51_009;
const SPELL_SOUL_BLAST: u32 = 50_992;
const SPELL_VAMPIRIC_BOLT: u32 = 51_016;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const ARTHAS_SPAWN: [f32; 4] = [3729.4614, 3520.386, 473.4048, 1.361];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const TALBOT_SPAWN: [f32; 4] = [3748.7627, 3614.0374, 473.4048, 4.5553];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const ARLOS_SPAWN: [f32; 4] = [3746.2825, 3616.3699, 473.4048, 4.5029];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const LERYSSA_SPAWN: [f32; 4] = [3751.0986, 3614.9219, 473.4048, 4.5029];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const THASSARIAN_MOVE: [f32; 3] = [3722.527, 3567.2583, 477.44086];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const LERYSSA_RUN_POS: [f32; 3] = [3726.751, 3568.1633, 477.44086];
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const LERYSSA_FACING: f32 = 4.537856;

fn pos4(c: [f32; 4]) -> Position {
    Position::new(c[0], c[1], c[2], c[3])
}

fn sched(me: ObjectGuid, ev: u32, delay_ms: u32) {
    with_state(me, |st| st.schedule_event(ev, delay_ms));
}

fn thassarian_cleanup(ctx: &mut Ctx, guids: [ObjectGuid; 4]) {
    let [arthas, talbot, arlos, leryssa] = guids;
    for target in [talbot, leryssa, arlos, arthas] {
        if !target.is_empty() {
            despawn_target(ctx, target, 0);
        }
    }
}

fn thassarian_just_summoned(ctx: &mut Ctx) {
    let Some((sg, entry)) = ctx.actor.as_ref().map(|a| (a.guid, unit_entry(a))) else {
        return;
    };
    let me = ctx.creature.guid;
    match entry {
        NPC_IMAGE_LICH_KING => {
            with_state(me, |st| st.guid_slots[0] = sg);
            set_unit_flags(ctx, sg, UnitFlags::NON_ATTACKABLE.bits());
            set_react(ctx, sg, REACT_PASSIVE);
            set_walk(ctx, sg, true);
        }
        NPC_COUNSELOR_TALBOT => {
            with_state(me, |st| {
                st.guid_slots[1] = sg;
                st.set_flag(FLAG_THASS_TALBOT_DIED, false);
            });
            with_state(sg, |st| st.guid_slots[0] = me);
            set_walk(ctx, sg, true);
        }
        NPC_GENERAL_ARLOS => {
            with_state(me, |st| st.guid_slots[2] = sg);
            with_state(sg, |st| st.guid_slots[0] = me);
            set_walk(ctx, sg, true);
            set_react(ctx, sg, REACT_PASSIVE);
            set_npc_flags(ctx, sg, NPCFlags1::NONE.bits());
            ctx.push_action(Act::StartWaypoint {
                target: sg,
                path_id: PATH_ARLOS,
                repeat: false,
            });
        }
        NPC_LERYSSA => {
            with_state(me, |st| st.guid_slots[3] = sg);
            with_state(sg, |st| st.guid_slots[0] = me);
            set_walk(ctx, sg, true);
            set_react(ctx, sg, REACT_PASSIVE);
            set_npc_flags(ctx, sg, NPCFlags1::NONE.bits());
            ctx.push_action(Act::StartWaypoint {
                target: sg,
                path_id: PATH_LERYSSA,
                repeat: false,
            });
        }
        _ => {}
    }
}

fn thassarian_step_intro(ctx: &mut Ctx, ev: u32, arthas: ObjectGuid, talbot: ObjectGuid) {
    let me = ctx.creature.guid;
    match ev {
        1 => {
            let stype = TempSummonType::CorpseTimedDespawn;
            summon(ctx, NPC_IMAGE_LICH_KING, pos4(ARTHAS_SPAWN), 120_000, stype);
            summon(
                ctx,
                NPC_COUNSELOR_TALBOT,
                pos4(TALBOT_SPAWN),
                120_000,
                stype,
            );
            with_state(me, |st| {
                st.set_flag(FLAG_THASS_TALBOT_DIED, false);
                st.schedule_event(2, 1_000);
            });
        }
        2 => {
            if !arthas.is_empty() {
                ctx.push_action(Act::StartWaypoint {
                    target: arthas,
                    path_id: PATH_ARTHAS,
                    repeat: false,
                });
            }
            sched(me, 3, 1_000);
        }
        3 => {
            if !talbot.is_empty() {
                ctx.push_action(Act::StartWaypoint {
                    target: talbot,
                    path_id: PATH_TALBOT,
                    repeat: false,
                });
            }
            sched(me, 4, 22_000);
        }
        4 => {
            if !talbot.is_empty() {
                note(
                    ctx,
                    "update_entry",
                    format!("target={talbot} entry={NPC_PRINCE_VALANAR}"),
                );
                ctx.push_action(Act::SetHpPct {
                    target: talbot,
                    pct: 100.0,
                });
                set_faction(ctx, talbot, FACTION_UNDEAD_SCOURGE);
                set_unit_flags(ctx, talbot, UnitFlags::NON_ATTACKABLE.bits());
                set_react(ctx, talbot, REACT_PASSIVE);
                set_stand(ctx, talbot, UnitStandStateType::Kneel);
            }
            sched(me, 5, 7_000);
        }
        5 => {
            if !talbot.is_empty() {
                talk(ctx, talbot, 0, None);
            }
            sched(me, 6, 9_000);
        }
        6 => {
            let stype = TempSummonType::CorpseTimedDespawn;
            summon(ctx, NPC_GENERAL_ARLOS, pos4(ARLOS_SPAWN), 120_000, stype);
            summon(ctx, NPC_LERYSSA, pos4(LERYSSA_SPAWN), 120_000, stype);
            sched(me, 7, 7_000);
        }
        7 => {
            if !talbot.is_empty() {
                talk(ctx, talbot, 1, None);
            }
        }
        _ => {}
    }
}

fn thassarian_step_confront(ctx: &mut Ctx, ev: u32, arthas: ObjectGuid, talbot: ObjectGuid) {
    let me = ctx.creature.guid;
    match ev {
        8 => {
            talk(ctx, me, 0, None);
            set_walk(ctx, me, false);
            let [x, y, z] = THASSARIAN_MOVE;
            move_point(ctx, me, 0, Position::xyz(x, y, z));
            sched(me, 9, 9_000);
        }
        9 => {
            talk(ctx, me, 1, None);
            sched(me, 10, 6_000);
        }
        10 => {
            if !arthas.is_empty() {
                note(ctx, "set_facing_to", format!("target={arthas} toward={me}"));
            }
            if !talbot.is_empty() {
                set_stand(ctx, talbot, UnitStandStateType::Stand);
            }
            sched(me, 11, 4_000);
        }
        11 => {
            if !arthas.is_empty() {
                talk(ctx, arthas, 1, None);
            }
            sched(me, 12, 18_000);
        }
        12 => {
            talk(ctx, me, 2, None);
            sched(me, 13, 10_000);
        }
        13 => {
            if !talbot.is_empty() {
                talk(ctx, talbot, 2, None);
            }
            sched(me, 14, 5_000);
        }
        14 => {
            if !arthas.is_empty() {
                if !talbot.is_empty() {
                    note(
                        ctx,
                        "set_facing_to",
                        format!("target={arthas} toward={talbot}"),
                    );
                }
                talk(ctx, arthas, 2, None);
            }
            sched(me, 15, 5_000);
        }
        15 => {
            if !arthas.is_empty() {
                note(ctx, "set_facing_to", format!("target={arthas} toward={me}"));
                emote(ctx, arthas, EMOTE_ONESHOT_POINT);
            }
            sched(me, 16, 5_000);
        }
        16 => {
            if !arthas.is_empty() {
                despawn_target(ctx, arthas, 0);
            }
            sched(me, 17, 3_000);
        }
        17 => {
            remove_unit_flags(ctx, me, UnitFlags::NON_ATTACKABLE.bits());
            if !talbot.is_empty() {
                talk(ctx, talbot, 3, None);
                set_faction(ctx, talbot, FACTION_VALANAR_COMBAT);
                remove_unit_flags(ctx, talbot, UnitFlags::NON_ATTACKABLE.bits());
                set_react(ctx, talbot, REACT_AGGRESSIVE);
                start_attack(ctx, talbot, me);
                with_state(me, |st| st.set_flag(FLAG_THASS_PRE_FIGHT_COMPLETE, true));
            }
        }
        _ => {}
    }
}

fn thassarian_step_aftermath(
    ctx: &mut Ctx,
    ev: u32,
    arlos_cached: ObjectGuid,
    leryssa_cached: ObjectGuid,
) {
    let (me, me_pos) = (ctx.creature.guid, ctx.creature.position);
    match ev {
        18 => {
            emote(ctx, me, EMOTE_STATE_READY1H);
            if !arlos_cached.is_empty() {
                talk(ctx, arlos_cached, 0, None);
                emote(ctx, arlos_cached, EMOTE_STATE_NONE);
                set_stand(ctx, arlos_cached, UnitStandStateType::Kneel);
                ctx.push_action(Act::remove_aura(arlos_cached, SPELL_STUN, None));
            }
            if !leryssa_cached.is_empty() {
                emote(ctx, leryssa_cached, EMOTE_STATE_NONE);
                ctx.push_action(Act::remove_aura(leryssa_cached, SPELL_STUN, None));
            }
            sched(me, 19, 3_000);
        }
        19 => {
            set_npc_flags(ctx, me, NPCFlags1::QUEST_GIVER.bits());
            let near_leryssa = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    a.is_creature
                        && a.is_alive
                        && unit_entry(a) == NPC_LERYSSA
                        && dist_3d(me_pos, a.position) <= 50.0
                })
                .map(|a| (a.guid, a.position));
            let leryssa = if let Some((lg, lp)) = near_leryssa {
                with_state(me, |st| st.guid_slots[3] = lg);
                move_point(ctx, me, POINT_ID_FACING, pos_facing(me_pos, lp));
                lg
            } else {
                leryssa_cached
            };
            if !leryssa.is_empty() {
                note(
                    ctx,
                    "set_facing_to",
                    format!("target={leryssa} toward={me}"),
                );
                if near_leryssa.is_none() {
                    note(
                        ctx,
                        "set_facing_to",
                        format!("target={me} toward={leryssa}"),
                    );
                }
            }
            sched(me, 20, 3_000);
        }
        20 => {
            let near_arlos = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    a.is_creature
                        && a.is_alive
                        && unit_entry(a) == NPC_GENERAL_ARLOS
                        && dist_3d(me_pos, a.position) <= 50.0
                })
                .map(|a| a.guid);
            let arlos = if let Some(ag) = near_arlos {
                with_state(me, |st| st.guid_slots[2] = ag);
                ag
            } else {
                arlos_cached
            };
            if !arlos.is_empty() {
                talk(ctx, arlos, 1, None);
                set_stand(ctx, arlos, UnitStandStateType::Dead);
            }
            if !leryssa_cached.is_empty() {
                talk(ctx, leryssa_cached, 0, None);
            }
            sched(me, 21, 5_000);
        }
        21 => {
            set_stand(ctx, me, UnitStandStateType::Kneel);
            talk(ctx, me, 3, None);
            sched(me, 22, 3_000);
        }
        _ => {}
    }
}

fn thassarian_step_epilogue(ctx: &mut Ctx, ev: u32, guids: [ObjectGuid; 4]) {
    let (me, leryssa) = (ctx.creature.guid, guids[3]);
    match ev {
        22 => {
            if !leryssa.is_empty() {
                set_walk(ctx, leryssa, false);
                let [x, y, z] = LERYSSA_RUN_POS;
                move_point(ctx, leryssa, 0, Position::xyz(x, y, z));
            }
            sched(me, 23, 2_000);
        }
        23 => {
            if !leryssa.is_empty() {
                talk(ctx, leryssa, 1, None);
                set_stand(ctx, leryssa, UnitStandStateType::Sit);
            }
            sched(me, 24, 5_000);
        }
        24 => {
            talk(ctx, me, 4, None);
            sched(me, 25, 10_000);
        }
        25 => {
            if !leryssa.is_empty() {
                talk(ctx, leryssa, 2, None);
            }
            sched(me, 26, 12_000);
        }
        26 => {
            talk(ctx, me, 5, None);
            sched(me, 27, 11_000);
        }
        27 => {
            if !leryssa.is_empty() {
                talk(ctx, leryssa, 3, None);
            }
            sched(me, 28, 12_000);
        }
        28 => {
            talk(ctx, me, 6, None);
            sched(me, 29, 35_000);
        }
        29 => {
            thassarian_cleanup(ctx, guids);
            note(
                ctx,
                "creature_respawn_time",
                format!("target={me} respawn_secs=30"),
            );
            despawn_self(ctx, 0);
        }
        _ => {}
    }
}

fn thassarian_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        if !st.has_flag(FLAG_THASS_STARTED) {
            return None;
        }
        if st.has_flag(FLAG_THASS_ARLOS_IN_POS) && st.has_flag(FLAG_THASS_LERYSSA_IN_POS) {
            st.set_flag(FLAG_THASS_ARLOS_IN_POS, false);
            st.set_flag(FLAG_THASS_LERYSSA_IN_POS, false);
            st.schedule_event(8, 1_000);
        }
        if st.has_flag(FLAG_THASS_TALBOT_DIED) && st.has_flag(FLAG_THASS_PRE_FIGHT_COMPLETE) {
            st.set_flag(FLAG_THASS_TALBOT_DIED, false);
            st.schedule_event(18, 0);
        }
        Some((st.update_events(ctx.diff_ms), st.guid_slots))
    });
    let Some((due, guids)) = step else {
        return;
    };
    for ev in due {
        match ev {
            1..=7 => thassarian_step_intro(ctx, ev, guids[0], guids[1]),
            8..=17 => thassarian_step_confront(ctx, ev, guids[0], guids[1]),
            18..=21 => thassarian_step_aftermath(ctx, ev, guids[2], guids[3]),
            22..=29 => thassarian_step_epilogue(ctx, ev, guids),
            _ => {}
        }
    }
}

/// C++ `npc_thassarian` (`zone_borean_tundra.cpp:771-1130`).
pub(super) fn npc_thassarian(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, EntityState::reset),
        CH::JustAppeared => {
            note(ctx, "restore_faction", format!("target={me}"));
            set_stand(ctx, me, UnitStandStateType::Stand);
            set_npc_flags(ctx, me, NPCFlags1::GOSSIP.bits());
        }
        CH::GossipSelect => {
            if ctx.gossip_list_id == 0
                && let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid)
            {
                ctx.push_action(Act::CloseGossipMenu { player: pg });
                set_npc_flags(ctx, me, NPCFlags1::NONE.bits());
                with_state(me, |st| {
                    st.set_flag(FLAG_THASS_STARTED, true);
                    let _ = st.track_guid_once(pg);
                });
                ctx.push_action(Act::StartWaypoint {
                    target: me,
                    path_id: PATH_THASSARIAN,
                    repeat: false,
                });
            }
            ctx.handled = false;
        }
        CH::WaypointReached if path_id(ctx) == PATH_THASSARIAN => {
            set_walk(ctx, me, false);
            emote(ctx, me, EMOTE_STATE_READY1H);
            sched(me, 1, 2_000);
        }
        CH::JustSummoned => thassarian_just_summoned(ctx),
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            let slot = match ctx.data_id {
                1 => Some(0),
                2 => Some(1),
                3 => Some(2),
                4 => Some(3),
                _ => match g.entry() {
                    NPC_IMAGE_LICH_KING => Some(0),
                    NPC_COUNSELOR_TALBOT | NPC_PRINCE_VALANAR => Some(1),
                    NPC_GENERAL_ARLOS => Some(2),
                    NPC_LERYSSA => Some(3),
                    _ => None,
                },
            };
            if let Some(idx) = slot {
                with_state(me, |st| st.guid_slots[idx] = g);
            }
        }
        CH::DoAction => with_state(me, |st| match ctx.action_id {
            ACTION_ARLOS_IN_POS => st.set_flag(FLAG_THASS_ARLOS_IN_POS, true),
            ACTION_LERYSSA_IN_POS => st.set_flag(FLAG_THASS_LERYSSA_IN_POS, true),
            ACTION_TALBOT_JUST_DIED => st.set_flag(FLAG_THASS_TALBOT_DIED, true),
            _ => {}
        }),
        CH::UpdateAi => thassarian_update(ctx),
        CH::JustDied => {
            let guids = with_state(me, |st| st.guid_slots);
            thassarian_cleanup(ctx, guids);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn notify_thassarian(ctx: &mut Ctx, flag_bit: u8, action_id: i32) {
    let me = ctx.creature.guid;
    let summoner = ctx
        .creature
        .owner_guid
        .filter(|g| !g.is_empty())
        .or_else(|| {
            with_state(me, |st| {
                (!st.guid_slots[0].is_empty()).then_some(st.guid_slots[0])
            })
        });
    if let Some(target) = summoner {
        with_state(target, |st| st.set_flag(flag_bit, true));
        ctx.push_action(Act::DoAction { target, action_id });
    }
}

/// C++ `npc_general_arlos` (`zone_borean_tundra.cpp:1133-1148`).
pub(super) fn npc_general_arlos(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if let Some(sg) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::WaypointReached if path_id(ctx) == PATH_ARLOS => {
            note(
                ctx,
                "add_unit_state",
                format!("target={me} state=UNIT_STATE_STUNNED"),
            );
            cast(ctx, me, me, SPELL_STUN, false);
            notify_thassarian(ctx, FLAG_THASS_ARLOS_IN_POS, ACTION_ARLOS_IN_POS);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_leryssa` (`zone_borean_tundra.cpp:1151-1167`).
pub(super) fn npc_leryssa(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if let Some(sg) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::WaypointReached if path_id(ctx) == PATH_LERYSSA => {
            let p = ctx.creature.position;
            move_point(
                ctx,
                me,
                POINT_ID_FACING,
                Position::new(p.x, p.y, p.z, LERYSSA_FACING),
            );
            note(
                ctx,
                "add_unit_state",
                format!("target={me} state=UNIT_STATE_STUNNED"),
            );
            cast(ctx, me, me, SPELL_STUN, false);
            notify_thassarian(ctx, FLAG_THASS_LERYSSA_IN_POS, ACTION_LERYSSA_IN_POS);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_counselor_talbot` (`zone_borean_tundra.cpp:1183-1235`).
pub(super) fn npc_counselor_talbot(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, EntityState::clear_events),
        CH::IsSummonedBy => {
            if let Some(sg) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::JustEngagedWith => with_state(me, |st| {
            st.clear_events();
            st.schedule_event(EV_TALBOT_DEFLECTION, rng_range(10_000, 20_000));
            st.schedule_event(EV_TALBOT_SOUL_BLAST, rng_range(4_000, 6_000));
            st.schedule_event(EV_TALBOT_VAMPIRIC_BOLT, 0);
        }),
        CH::UpdateAi if ctx.creature.in_combat && ctx.creature.area_id == AREA_LAST_RITES => {
            let victim = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty());
            let due = with_state(me, |st| {
                let events = st.update_events(ctx.diff_ms);
                for &ev in &events {
                    match ev {
                        EV_TALBOT_DEFLECTION => {
                            st.schedule_event(ev, rng_range(10_000, 20_000));
                        }
                        EV_TALBOT_SOUL_BLAST => st.schedule_event(ev, rng_range(4_000, 6_000)),
                        EV_TALBOT_VAMPIRIC_BOLT => st.schedule_event(ev, rng_range(3_000, 4_000)),
                        _ => {}
                    }
                }
                events
            });
            for ev in due {
                match ev {
                    EV_TALBOT_DEFLECTION => cast(ctx, me, me, SPELL_DEFLECTION, false),
                    EV_TALBOT_SOUL_BLAST => {
                        if let Some(v) = victim {
                            cast(ctx, me, v, SPELL_SOUL_BLAST, false);
                        }
                    }
                    EV_TALBOT_VAMPIRIC_BOLT => {
                        if let Some(v) = victim {
                            cast(ctx, me, v, SPELL_VAMPIRIC_BOLT, false);
                        }
                    }
                    _ => {}
                }
            }
        }
        CH::JustDied => notify_thassarian(ctx, FLAG_THASS_TALBOT_DIED, ACTION_TALBOT_JUST_DIED),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
