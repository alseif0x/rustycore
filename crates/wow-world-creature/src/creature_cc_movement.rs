// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live creature Fear (`FleeingMovementGenerator`, `UnitState::FLEEING`) and Confuse
//! (`ConfusedMovementGenerator`, `UnitState::CONFUSED`) movement execution + `NOT_MOVE`
//! (`STUNNED | ROOT`) spline interruption for Wave P2.190 and W3-7 terrain/LOS/Detour parity.
//!
//! C++ anchors:
//! - `Unit.cpp:10765-10870` (`Unit::SetControlled`, `ApplyControlStatesIfNeeded`)
//! - `FleeingMovementGenerator.cpp:34-221` (`FleeingMovementGenerator`)
//! - `ConfusedMovementGenerator.cpp:28-128` (`ConfusedMovementGenerator`)

use wow_constants::UnitState;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types;
use wow_packet::ServerPacket;
use wow_packet::packets::movement::{MonsterMove, MonsterMoveStop, MovementMonsterSpline};
use wow_world_core::creature_movement::{
    ChaseTargetSnapshotLikeCpp, ChaseTickOutcomeLikeCpp, CreatureMovementLikeCpp,
};
use wow_world_core::pathfinder::WorldMMapPathfinderWorkerLikeCpp;
use wow_world_core::session::MMapRuntimeConfigLikeCpp;
use wow_world_core::terrain::LiveTerrainHeights;
use wow_world_entities::creature_movement_adapter::{
    creature_path_request_like_cpp, resolve_creature_detour_path_like_cpp,
    trace_monster_move_packet_like_cpp,
};

/// Result of the CC movement priority check at the start of `step_creature_movement_on_view_like_cpp`.
pub(crate) enum CcMovementTickDecisionLikeCpp {
    /// No active CC movement overrides normal movement (`Chase`/`Random`/`Waypoint` proceed).
    FallThrough,
    /// CC state owns movement this tick (with an optional `MonsterMove` / `MonsterMoveStop` packet).
    Handled(Option<Vec<u8>>),
}

fn stop_spline_bytes_like_cpp(
    creature: &mut CreatureMovementLikeCpp<'_>,
    guid: ObjectGuid,
) -> Option<Vec<u8>> {
    creature.stop_move_spline_like_cpp().map(|stop| {
        MonsterMoveStop {
            mover_guid: guid,
            current_pos: stop.position,
            spline_id: stop.spline_id,
        }
        .to_bytes()
    })
}

fn cc_outcome_to_packet_bytes_like_cpp(
    source: &'static str,
    creature: &CreatureMovementLikeCpp<'_>,
    guid: ObjectGuid,
    outcome: ChaseTickOutcomeLikeCpp,
) -> Option<Vec<u8>> {
    match outcome {
        ChaseTickOutcomeLikeCpp::Idle => None,
        ChaseTickOutcomeLikeCpp::Stopped(stop) => Some(
            MonsterMoveStop {
                mover_guid: guid,
                current_pos: stop.position,
                spline_id: stop.spline_id,
            }
            .to_bytes(),
        ),
        ChaseTickOutcomeLikeCpp::Launched(from, move_spline) => {
            let packet_spline = MovementMonsterSpline::from_move_spline(&move_spline);
            let bytes = MonsterMove {
                mover_guid: guid,
                current_pos: from,
                spline: packet_spline.clone(),
            }
            .to_bytes();
            trace_monster_move_packet_like_cpp(
                source,
                guid,
                creature.creature,
                &move_spline,
                &packet_spline,
                &bytes,
            );
            Some(bytes)
        }
    }
}

/// Enforce C++ CC movement priority (`STUNNED | ROOT` > `CONFUSED` > `FLEEING`) on a canonical
/// creature before normal `Random` / `Waypoint` / `Chase` generators advance.
///
/// Passes map `terrain` and Detour `mmap_pathfinder` into Fear/Confuse so destinations clamp
/// to valid terrain/VMap ground height and respect VMap/dynamic-GO LOS and navmesh geometry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_creature_cc_movement_like_cpp(
    creature: &mut CreatureMovementLikeCpp<'_>,
    guid: ObjectGuid,
    mmap_config: &MMapRuntimeConfigLikeCpp,
    mmap_pathfinder: Option<&WorldMMapPathfinderWorkerLikeCpp>,
    terrain: Option<&LiveTerrainHeights>,
    flee_source_pos: Option<Position>,
    chase_target: Option<ChaseTargetSnapshotLikeCpp>,
    diff_ms: u32,
) -> CcMovementTickDecisionLikeCpp {
    let not_move = creature
        .creature
        .unit()
        .has_unit_state(UnitState::NOT_MOVE.bits());
    let is_confused = creature
        .creature
        .unit()
        .has_unit_state(UnitState::CONFUSED.bits());
    let is_fleeing = creature
        .creature
        .unit()
        .has_unit_state(UnitState::FLEEING.bits());

    // 1. `STUNNED` or `ROOT` (`UNIT_STATE_NOT_MOVE`) immediately halts any active spline
    //    (including active flee/confuse/chase splines) without retiring Chase so it resumes on clear.
    if not_move {
        creature
            .creature
            .unit_mut()
            .clear_unit_state((UnitState::CONFUSED_MOVE | UnitState::FLEEING_MOVE).bits());
        let stop = stop_spline_bytes_like_cpp(creature, guid);
        return CcMovementTickDecisionLikeCpp::Handled(stop);
    }

    // 2. `UNIT_STATE_CONFUSED`: `ConfusedMovementGenerator` (Polymorph / Blind / Confuse).
    if is_confused {
        let owner_ignores_pathfinding = creature
            .creature
            .unit()
            .has_unit_state(UnitState::IGNORE_PATHFINDING.bits());
        let source_map_id = creature.map_id();
        let source_instance_id = creature.instance_id();
        let phase_shift = creature.phase_shift().clone();
        let should_try_pathfinding =
            mmap_config.should_try_pathfinding_like_cpp(source_map_id, owner_ignores_pathfinding);

        let outcome = creature.step_runtime_confused_movement_like_cpp(
            diff_ms,
            should_try_pathfinding,
            terrain,
            |query| {
                resolve_creature_detour_path_like_cpp(
                    mmap_pathfinder,
                    guid,
                    creature_path_request_like_cpp(
                        query,
                        source_map_id,
                        source_instance_id,
                        &phase_shift,
                    ),
                )
            },
        );
        let pkt = cc_outcome_to_packet_bytes_like_cpp("confused", creature, guid, outcome);
        return CcMovementTickDecisionLikeCpp::Handled(pkt);
    }

    // 3. `UNIT_STATE_FLEEING`: `FleeingMovementGenerator` (Fear / Psychic Scream / Intimidating Shout).
    if is_fleeing {
        let fear_caster = creature
            .creature
            .unit()
            .subsystems()
            .auras
            .applied_aura_types
            .get(&aura_types::SPELL_AURA_MOD_FEAR)
            .and_then(|v| v.first())
            .map(|a| a.caster_guid)
            .or_else(|| creature.creature.ai_ownership().combat_target)
            .unwrap_or(ObjectGuid::EMPTY);
        let source_pos = flee_source_pos.or_else(|| chase_target.map(|t| t.position));
        let owner_ignores_pathfinding = creature
            .creature
            .unit()
            .has_unit_state(UnitState::IGNORE_PATHFINDING.bits());
        let source_map_id = creature.map_id();
        let source_instance_id = creature.instance_id();
        let phase_shift = creature.phase_shift().clone();
        let should_try_pathfinding =
            mmap_config.should_try_pathfinding_like_cpp(source_map_id, owner_ignores_pathfinding);

        let outcome = creature.step_runtime_fleeing_movement_like_cpp(
            diff_ms,
            fear_caster,
            source_pos,
            should_try_pathfinding,
            terrain,
            |query| {
                resolve_creature_detour_path_like_cpp(
                    mmap_pathfinder,
                    guid,
                    creature_path_request_like_cpp(
                        query,
                        source_map_id,
                        source_instance_id,
                        &phase_shift,
                    ),
                )
            },
        );
        let pkt = cc_outcome_to_packet_bytes_like_cpp("fleeing", creature, guid, outcome);
        return CcMovementTickDecisionLikeCpp::Handled(pkt);
    }

    // 4. CC cleared: finalize any lingering Fear/Confuse generator so Chase/Random/Waypoint resumes.
    let had_cc_gen = {
        let rt = creature.creature.runtime_like_cpp_mut();
        rt.active_confused_generator.take().is_some()
            || rt.active_fleeing_generator.take().is_some()
    };
    if had_cc_gen {
        creature
            .creature
            .unit_mut()
            .clear_unit_state((UnitState::CONFUSED_MOVE | UnitState::FLEEING_MOVE).bits());
        let _ = creature.stop_move_spline_like_cpp();
    }

    CcMovementTickDecisionLikeCpp::FallThrough
}
