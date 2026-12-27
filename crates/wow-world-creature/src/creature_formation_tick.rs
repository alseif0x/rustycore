// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `CreatureGroup` formation runtime (`CreatureGroups.cpp`, `FormationMovementGenerator.cpp`,
//! Wave P2.213 / `#48`):
//! - Non-recursive aggro propagation (`MemberEngagingTarget`: `FLAG_MEMBERS_ASSIST_LEADER = 1`,
//!   `FLAG_LEADER_ASSISTS_MEMBER = 2`) with `SMSG_AI_REACTION` broadcast outside `MapManager`;
//! - `FormationReset` on leader evade or death (`MoveIdle` + `MonsterMoveStop`);
//! - `LeaderStartedMoving` & `FormationMovementGenerator` (`FLAG_IDLE_IN_FORMATION = 0x200`,
//!   `FollowAngle + PI`, `LeaderWaypointIDs[0..2]` `2*PI - angle` mirror, `1200ms` cadence,
//!   `1.65s` predictive catchup splines, `SMSG_ON_MONSTER_MOVE` broadcasts outside `MapManager`).

use std::f32::consts::PI;

use wow_constants::AiReaction;
use wow_core::{ObjectGuid, Position};
use wow_entities::CreatureAiState;
use wow_map::FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP;
use wow_movement::{
    FormationMovementAction, FormationMovementGenerator, FormationUnitSnapshot, MoveSplineInit,
    UNIT_STATE_FOLLOW_FORMATION_LIKE_CPP, UNIT_STATE_FOLLOW_FORMATION_MOVE_LIKE_CPP,
};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::AIReaction;
use wow_packet::packets::movement::{MonsterMove, MonsterMoveStop, MovementMonsterSpline};
use wow_world_core::creature_movement::CreatureMovementLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;

struct QueuedFormationPacketLikeCpp {
    map_id: u16,
    instance_id: u32,
    source_position: Position,
    visibility_range: f32,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy)]
struct LeaderFormationSnapshotLikeCpp {
    guid: ObjectGuid,
    alive: bool,
    in_combat: bool,
    returning_home: bool,
    position: Position,
    orientation: f32,
    spline_finalized: bool,
    spline_id: u32,
    spline_destination: Position,
    spline_velocity: f32,
    walk_speed: f32,
    current_waypoint: Option<u8>,
}

/// C++ `CreatureGroup::CanLeaderStartMoving()` check over the admitted creature store
/// before stepping a formation leader's idle/waypoint/random movement.
#[must_use]
pub(crate) fn can_formation_leader_start_moving_on_store_like_cpp(
    store: &crate::AdmittedCanonicalCreatureStoreLikeCpp<'_>,
    map_id: u16,
    instance_id: u32,
    leader_guid: ObjectGuid,
) -> bool {
    let Some(leader) = store.phase_creature_like_cpp(map_id, instance_id, leader_guid) else {
        return true;
    };
    let Some(info) = leader.formation_info_like_cpp() else {
        return true;
    };
    if info.leader_spawn_id == 0 || info.leader_spawn_id != leader.spawn_id() {
        return true;
    }
    if leader.is_in_combat() || leader.ai_state() == CreatureAiState::Returning {
        return true;
    }
    let leader_spawn_id = info.leader_spawn_id;
    for other_guid in store.phase_creature_guids_like_cpp(map_id, instance_id) {
        if other_guid == leader_guid {
            continue;
        }
        let Some(other) = store.phase_creature_like_cpp(map_id, instance_id, other_guid) else {
            continue;
        };
        if !other.is_alive() {
            continue;
        }
        if other
            .formation_info_like_cpp()
            .is_some_and(|m| m.leader_spawn_id == leader_spawn_id)
            && (other.is_in_combat()
                || other.ai_ownership().combat_target.is_some()
                || other.ai_state() == CreatureAiState::Returning)
        {
            return false;
        }
    }
    true
}

/// Advance all live creature formations on every loaded map:
/// 1. Propagate aggro (`MemberEngagingTarget`) for newly engaged formation members.
/// 2. Reset formation following (`FormationReset`) when a leader evades or dies.
/// 3. Step `FormationMovementGenerator` for `FLAG_IDLE_IN_FORMATION` followers.
/// 4. Deliver all `SMSG_AI_REACTION`, `SMSG_ON_MONSTER_MOVE`, and `MonsterMoveStop`
///    packets to nearby players strictly outside `MapManager` locks.
pub fn tick_creature_formations_on_maps_like_cpp(
    phases: &crate::AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
) -> usize {
    let queued: Vec<QueuedFormationPacketLikeCpp> = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let mut packets = Vec::new();

        // 1. Propagate aggro from committed creature aggro starts.
        for cmd in &phases.aggro_committed_starts {
            let Some(managed) = guard.find_map_mut(u32::from(cmd.map_id), cmd.instance_id) else {
                continue;
            };
            let map = managed.map_mut();
            let assisted =
                map.propagate_formation_aggro_like_cpp(cmd.attacker_guid, cmd.victim_guid);
            for companion_guid in assisted {
                if let Some(c) = map.get_typed_creature(companion_guid) {
                    packets.push(QueuedFormationPacketLikeCpp {
                        map_id: cmd.map_id,
                        instance_id: cmd.instance_id,
                        source_position: c.position(),
                        visibility_range: c.visibility_range_like_cpp(),
                        bytes: AIReaction {
                            unit_guid: companion_guid,
                            reaction: AiReaction::Hostile,
                        }
                        .to_bytes(),
                    });
                }
            }
        }

        // 2. Reset formations (`CreatureGroup::FormationReset`) on leader evade or death.
        let mut reset_candidates: Vec<(u16, u32, ObjectGuid)> = Vec::new();
        for cmd in &phases.aggro_committed_stops {
            reset_candidates.push((cmd.map_id, cmd.instance_id, cmd.attacker_guid));
        }
        for &(map_id, instance_id, creature_guid) in &phases.lifecycle.died_guids_like_cpp {
            reset_candidates.push((map_id, instance_id, creature_guid));
        }
        for cmd in &phases.player_melee.commands {
            if let Some(kill) = &cmd.killed_creature {
                reset_candidates.push((cmd.map_id, cmd.instance_id, kill.creature_guid));
            }
        }
        for (map_id, instance_id, guid) in reset_candidates {
            let Some(managed) = guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let map = managed.map_mut();
            let leader_spawn_id = map
                .get_typed_creature(guid)
                .and_then(|c| {
                    c.formation_info_like_cpp()
                        .map(|info| (c.spawn_id(), info.leader_spawn_id))
                })
                .filter(|&(spawn_id, leader_spawn_id)| spawn_id != 0 && spawn_id == leader_spawn_id)
                .map(|(_, leader_spawn_id)| leader_spawn_id);
            let Some(leader_spawn_id) = leader_spawn_id else {
                continue;
            };
            let reset_guids = map.reset_formation_like_cpp(leader_spawn_id);
            for member_guid in reset_guids {
                if let Some(member) = map.get_typed_creature(member_guid) {
                    let spline_id = member.ai_ownership().spline_id;
                    packets.push(QueuedFormationPacketLikeCpp {
                        map_id,
                        instance_id,
                        source_position: member.position(),
                        visibility_range: member.visibility_range_like_cpp(),
                        bytes: MonsterMoveStop {
                            mover_guid: member_guid,
                            current_pos: member.position(),
                            spline_id,
                        }
                        .to_bytes(),
                    });
                }
            }
        }

        // 3. Advance `FormationMovementGenerator` for all idle-in-formation followers.
        if diff_ms > 0 {
            guard.do_for_all_maps_mut(|managed| {
                let map_id = managed.map_id() as u16;
                let instance_id = managed.instance_id();
                let map = managed.map_mut();
                let leader_spawn_ids = map.creature_group_leader_spawn_ids_like_cpp();
                for leader_spawn_id in leader_spawn_ids {
                    let Some(leader_guid) =
                        map.creature_group_leader_guid_like_cpp(leader_spawn_id)
                    else {
                        continue;
                    };
                    let Some(leader_snap) = snapshot_formation_leader_like_cpp(map, leader_guid)
                    else {
                        continue;
                    };
                    let members = map.creature_group_members_like_cpp(leader_spawn_id);
                    for member_guid in members {
                        if member_guid == leader_guid {
                            continue;
                        }
                        if let Some(pkt) = step_formation_follower_on_map_like_cpp(
                            map,
                            map_id,
                            instance_id,
                            member_guid,
                            leader_snap,
                            diff_ms,
                        ) {
                            packets.push(pkt);
                        }
                    }
                }
            });
        }

        packets
    };

    if queued.is_empty() {
        return 0;
    }

    let recipients = registry.creature_text_recipients(|_| None);
    let mut delivered = 0usize;
    for pkt in queued {
        for r in &recipients {
            if !r.is_in_world || r.map_id != pkt.map_id || r.instance_id != pkt.instance_id {
                continue;
            }
            let dx = r.position.x - pkt.source_position.x;
            let dy = r.position.y - pkt.source_position.y;
            let max_r = pkt.visibility_range.max(90.0);
            if dx * dx + dy * dy <= max_r * max_r
                && registry
                    .try_send_current_packet(r.registration, pkt.bytes.clone())
                    .is_ok()
            {
                delivered += 1;
            }
        }
    }
    delivered
}

fn snapshot_formation_leader_like_cpp(
    map: &wow_map::ManagedMapInnerLikeCpp,
    leader_guid: ObjectGuid,
) -> Option<LeaderFormationSnapshotLikeCpp> {
    let leader = map.get_typed_creature(leader_guid)?;
    let pos = leader.position();
    let spline = leader.runtime_like_cpp().active_move_spline.as_ref();
    let spline_finalized = spline.is_none_or(|s| s.finalized());
    let spline_id = spline
        .map(|s| s.id())
        .unwrap_or_else(|| leader.ai_ownership().spline_id);
    let spline_destination = spline
        .and_then(|s| s.current_destination().or_else(|| s.final_destination()))
        .or(leader.ai_ownership().move_target)
        .unwrap_or(pos);
    let walk_speed = 2.5_f32;
    let spline_velocity = spline
        .map(|s| s.velocity())
        .filter(|&v| v > 0.0)
        .unwrap_or(walk_speed);
    Some(LeaderFormationSnapshotLikeCpp {
        guid: leader_guid,
        alive: leader.is_alive(),
        in_combat: leader.is_in_combat() || leader.ai_ownership().combat_target.is_some(),
        returning_home: leader.ai_state() == CreatureAiState::Returning,
        position: pos,
        orientation: pos.orientation,
        spline_finalized,
        spline_id,
        spline_destination,
        spline_velocity,
        walk_speed,
        current_waypoint: leader.current_waypoint_node_id_like_cpp(),
    })
}

fn step_formation_follower_on_map_like_cpp(
    map: &mut wow_map::ManagedMapInnerLikeCpp,
    map_id: u16,
    instance_id: u32,
    member_guid: ObjectGuid,
    leader: LeaderFormationSnapshotLikeCpp,
    diff_ms: u32,
) -> Option<QueuedFormationPacketLikeCpp> {
    let member = map.get_typed_creature_mut(member_guid)?;
    let info = *member.formation_info_like_cpp()?;
    if info.group_ai & FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP == 0 {
        return None;
    }
    if !member.is_alive()
        || member.is_in_combat()
        || member.ai_ownership().combat_target.is_some()
        || member.ai_state() == CreatureAiState::Returning
    {
        return None;
    }
    if !leader.alive || leader.in_combat || leader.returning_home {
        return None;
    }

    // C++ `CreatureGroup::LeaderStartedMoving()` (`CreatureGroups.cpp:276-293`):
    // invert relative angle by `+ PI` and initialize `FormationMovementGenerator`.
    if member.active_formation_generator_like_cpp().is_none() {
        let mut generator = FormationMovementGenerator::new(
            leader.guid,
            info.follow_dist,
            info.follow_angle_radians + PI,
            info.leader_waypoint_ids[0],
            info.leader_waypoint_ids[1],
        );
        let init_snap = build_formation_snapshot_like_cpp(member, leader);
        let _ = generator.initialize_like_cpp(true, init_snap);
        member.set_active_formation_generator_like_cpp(Some(generator));
    }

    // C++ `FormationMovementGenerator::DoUpdate`: while follower spline is in flight,
    // keep `SetHomePosition(GetPosition())` synced (`FormationMovementGenerator.cpp:90-91`).
    let owner_moving = member
        .runtime_like_cpp()
        .active_move_spline
        .as_ref()
        .is_some_and(|s| !s.finalized());
    if owner_moving {
        let cur_pos = member.position();
        member.set_ai_home_position(cur_pos);
    }

    let snapshot = build_formation_snapshot_like_cpp(member, leader);
    let action = member
        .active_formation_generator_like_cpp_mut()?
        .update_like_cpp(true, diff_ms, snapshot);

    let visibility_range = member.visibility_range_like_cpp();
    match action {
        FormationMovementAction::Continue => None,
        FormationMovementAction::Finished => {
            member.set_active_formation_generator_like_cpp(None);
            None
        }
        FormationMovementAction::StopMoving => {
            let mut view = CreatureMovementLikeCpp::canonical_like_cpp(member);
            view.stop_move_spline_like_cpp()
                .map(|stop| QueuedFormationPacketLikeCpp {
                    map_id,
                    instance_id,
                    source_position: stop.position,
                    visibility_range,
                    bytes: MonsterMoveStop {
                        mover_guid: member_guid,
                        current_pos: stop.position,
                        spline_id: stop.spline_id,
                    }
                    .to_bytes(),
                })
        }
        FormationMovementAction::Arrived(arrival) => {
            if arrival.clear_formation_move {
                member
                    .unit_mut()
                    .clear_unit_state(UNIT_STATE_FOLLOW_FORMATION_MOVE_LIKE_CPP);
            }
            let mut pos = member.position();
            pos.orientation = arrival.facing;
            member.unit_mut().world_mut().relocate(pos);
            member.set_ai_home_position(pos);
            None
        }
        FormationMovementAction::Launch(plan) => {
            member
                .unit_mut()
                .add_unit_state(UNIT_STATE_FOLLOW_FORMATION_LIKE_CPP | plan.add_unit_state);
            let mut view = CreatureMovementLikeCpp::canonical_like_cpp(member);
            let spline_id = view.spline_id().saturating_add(1);
            let mut init = MoveSplineInit::new(spline_id);
            init.move_to(plan.destination);
            init.set_velocity(plan.velocity.max(0.5));
            let (from, move_spline) =
                view.launch_move_spline_init_like_cpp(&mut init, plan.destination)?;
            let packet_spline = MovementMonsterSpline::from_move_spline(&move_spline);
            let bytes = MonsterMove {
                mover_guid: member_guid,
                current_pos: from,
                spline: packet_spline,
            }
            .to_bytes();
            Some(QueuedFormationPacketLikeCpp {
                map_id,
                instance_id,
                source_position: from,
                visibility_range,
                bytes,
            })
        }
    }
}

fn build_formation_snapshot_like_cpp(
    member: &wow_entities::Creature,
    leader: LeaderFormationSnapshotLikeCpp,
) -> FormationUnitSnapshot {
    let owner_spline_finalized = member
        .runtime_like_cpp()
        .active_move_spline
        .as_ref()
        .is_none_or(|s| s.finalized());
    FormationUnitSnapshot {
        owner_alive: member.is_alive(),
        owner_unit_state: member.unit().unit_state(),
        owner_position: member.position(),
        owner_movespline_finalized: owner_spline_finalized,
        owner_has_formation_move: member
            .unit()
            .has_unit_state(UNIT_STATE_FOLLOW_FORMATION_MOVE_LIKE_CPP),
        movement_prevented_by_casting: member
            .unit()
            .has_unit_state(wow_constants::UnitState::CASTING.bits()),
        target_exists: leader.alive,
        target_position: leader.position,
        target_orientation: leader.orientation,
        target_movespline_finalized: leader.spline_finalized,
        target_spline_id: leader.spline_id,
        target_spline_destination: leader.spline_destination,
        target_spline_velocity: leader.spline_velocity,
        target_walk_speed: leader.walk_speed,
        target_is_creature: true,
        formation_leader_current_waypoint: leader.current_waypoint,
    }
}
