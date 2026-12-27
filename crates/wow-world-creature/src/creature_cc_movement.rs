// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live creature Fear (`FleeingMovementGenerator`, `UnitState::FLEEING`) and Confuse
//! (`ConfusedMovementGenerator`, `UnitState::CONFUSED`) movement execution + `NOT_MOVE`
//! (`STUNNED | ROOT`) spline interruption for Wave P2.190.
//!
//! C++ anchors:
//! - `Unit.cpp:10765-10870` (`Unit::SetControlled`, `ApplyControlStatesIfNeeded`)
//! - `FleeingMovementGenerator.cpp:34-120` (`FleeingMovementGenerator`)
//! - `ConfusedMovementGenerator.cpp:28-115` (`ConfusedMovementGenerator`)

use wow_constants::UnitState;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types;
use wow_movement::{
    ConfusedMovementAction, ConfusedMovementGenerator, ConfusedPathResult, ConfusedUnitSnapshot,
    FleeingMovementAction, FleeingMovementGenerator, FleeingPathResult, FleeingRandomInputs,
    FleeingUnitSnapshot, MoveSplineInit,
};
use wow_packet::ServerPacket;
use wow_packet::packets::movement::{MonsterMove, MonsterMoveStop, MovementMonsterSpline};
use wow_world_core::creature_movement::{
    ChaseTargetSnapshotLikeCpp, CreatureMovementLikeCpp, CreatureMovementQueriesLikeCpp as _,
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

fn launch_cc_spline_bytes_like_cpp(
    creature: &mut CreatureMovementLikeCpp<'_>,
    guid: ObjectGuid,
    destination: Position,
    walk: bool,
) -> Option<Vec<u8>> {
    let spline_id = creature.spline_id().saturating_add(1);
    let mut init = MoveSplineInit::new(spline_id);
    init.set_walk(walk);
    init.move_to(destination);
    let (from, move_spline) = creature.launch_move_spline_init_like_cpp(&mut init, destination)?;
    let packet_spline = MovementMonsterSpline::from_move_spline(&move_spline);
    Some(
        MonsterMove {
            mover_guid: guid,
            current_pos: from,
            spline: packet_spline,
        }
        .to_bytes(),
    )
}

/// Enforce C++ CC movement priority (`STUNNED | ROOT` > `CONFUSED` > `FLEEING`) on a canonical
/// creature before normal `Random` / `Waypoint` / `Chase` generators advance.
pub(crate) fn step_creature_cc_movement_like_cpp(
    creature: &mut CreatureMovementLikeCpp<'_>,
    guid: ObjectGuid,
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
        {
            let rt = creature.creature.runtime_like_cpp_mut();
            rt.active_fleeing_generator = None;
        }
        creature
            .creature
            .unit_mut()
            .clear_unit_state(UnitState::FLEEING_MOVE.bits());
        let pos = creature.position();
        let spline_finalized = creature.movement_finished();
        let dist_roll = creature
            .creature
            .runtime_like_cpp_mut()
            .next_unit_roll_like_cpp() as f32;
        let angle_roll = creature
            .creature
            .runtime_like_cpp_mut()
            .next_unit_roll_like_cpp() as f32;
        let snapshot = ConfusedUnitSnapshot {
            owner_position: pos,
            owner_alive: creature.is_alive(),
            can_move: true,
            movement_prevented_by_casting: false,
            move_spline_finalized: spline_finalized,
            has_los_to_destination: true,
            path_result: ConfusedPathResult::Success,
            travel_time_ms: 800,
            random_delay_ms: 800,
            random_distance_roll: dist_roll,
            random_angle_roll: angle_roll,
        };
        let mut mov_gen = creature
            .creature
            .runtime_like_cpp_mut()
            .active_confused_generator
            .take()
            .unwrap_or_else(ConfusedMovementGenerator::new);
        let needs_init = mov_gen.reference() == Position::new(0.0, 0.0, 0.0, 0.0)
            && mov_gen.set_confused_flag_calls == 0;
        let action = if needs_init {
            let _ = mov_gen.initialize_like_cpp(true, snapshot);
            mov_gen.update_like_cpp(true, diff_ms, snapshot)
        } else {
            mov_gen.update_like_cpp(true, diff_ms, snapshot)
        };
        creature
            .creature
            .runtime_like_cpp_mut()
            .active_confused_generator = Some(mov_gen);
        creature
            .creature
            .unit_mut()
            .add_unit_state(UnitState::CONFUSED_MOVE.bits());

        let pkt = match action {
            ConfusedMovementAction::Launch(plan) => {
                launch_cc_spline_bytes_like_cpp(creature, guid, plan.destination, plan.walk)
            }
            ConfusedMovementAction::StopMoving => stop_spline_bytes_like_cpp(creature, guid),
            _ => None,
        };
        return CcMovementTickDecisionLikeCpp::Handled(pkt);
    }

    // 3. `UNIT_STATE_FLEEING`: `FleeingMovementGenerator` (Fear / Psychic Scream / Intimidating Shout).
    if is_fleeing {
        {
            let rt = creature.creature.runtime_like_cpp_mut();
            rt.active_confused_generator = None;
        }
        creature
            .creature
            .unit_mut()
            .clear_unit_state(UnitState::CONFUSED_MOVE.bits());
        let pos = creature.position();
        let spline_finalized = creature.movement_finished();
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
        let angle_roll = creature
            .creature
            .runtime_like_cpp_mut()
            .next_unit_roll_like_cpp() as f32;
        let snapshot = FleeingUnitSnapshot {
            owner_position: pos,
            owner_alive: creature.is_alive(),
            can_move: true,
            movement_prevented_by_casting: false,
            move_spline_finalized: spline_finalized,
            has_los_to_destination: true,
            path_result: FleeingPathResult::Success,
            travel_time_ms: 1_500,
            random_delay_ms: 800,
            flee_target_position: source_pos,
            random: FleeingRandomInputs {
                fallback_angle: angle_roll * std::f32::consts::TAU,
                distance_factor: 0.75,
                angle_offset: 0.0,
                quiet_angle: angle_roll * std::f32::consts::TAU,
            },
        };
        let mut mov_gen = creature
            .creature
            .runtime_like_cpp_mut()
            .active_fleeing_generator
            .take()
            .unwrap_or_else(|| FleeingMovementGenerator::new(fear_caster));
        let action = if mov_gen.set_fleeing_flag_calls == 0 {
            mov_gen.initialize_like_cpp(true, snapshot)
        } else {
            mov_gen.update_like_cpp(true, diff_ms, snapshot)
        };
        creature
            .creature
            .runtime_like_cpp_mut()
            .active_fleeing_generator = Some(mov_gen);
        creature
            .creature
            .unit_mut()
            .add_unit_state(UnitState::FLEEING_MOVE.bits());

        let pkt = match action {
            FleeingMovementAction::Launch(plan) => {
                launch_cc_spline_bytes_like_cpp(creature, guid, plan.destination, plan.walk)
            }
            FleeingMovementAction::StopMoving => stop_spline_bytes_like_cpp(creature, guid),
            _ => None,
        };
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
