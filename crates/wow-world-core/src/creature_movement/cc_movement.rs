//! Confuse (`ConfusedMovementGenerator`) and Fear (`FleeingMovementGenerator`)
//! movement execution with terrain/VMap ground-Z clamping, line-of-sight gating,
//! and Detour navmesh pathfinding.
//!
//! C++ anchors:
//! - `ConfusedMovementGenerator.cpp:43-128` (`DoInitialize`, `DoUpdate`)
//! - `FleeingMovementGenerator.cpp:49-221` (`DoInitialize`, `DoUpdate`, `SetTargetLocation`, `GetPoint`)
//! - `Object.cpp:1373-1431` (`WorldObject::UpdateAllowedPositionZ`)
//! - `Object.cpp:3484-3575` (`WorldObject::MovePositionToFirstCollision`)

use wow_movement::{
    CONFUSED_PATH_LENGTH_LIMIT_LIKE_CPP, CONFUSED_RANDOM_DELAY_MAX_MS_LIKE_CPP,
    CONFUSED_RANDOM_DELAY_MIN_MS_LIKE_CPP, ConfusedMovementAction, ConfusedMovementGenerator,
    ConfusedPathResult, ConfusedUnitSnapshot, FLEEING_PATH_LENGTH_LIMIT_LIKE_CPP,
    FLEEING_RANDOM_DELAY_MAX_MS_LIKE_CPP, FLEEING_RANDOM_DELAY_MIN_MS_LIKE_CPP,
    FleeingMovementAction, FleeingMovementGenerator, FleeingPathResult, FleeingRandomInputs,
    FleeingUnitSnapshot, MovementGenerator as _, MovementGeneratorFlags,
    compute_confused_destination_like_cpp, compute_flee_destination_like_cpp,
};

use super::*;

fn confused_path_result_from_path_type_like_cpp(path_type: PathType) -> ConfusedPathResult {
    // C++ `ConfusedMovementGenerator.cpp:110-112`: reject NOPATH, SHORTCUT, and FARFROMPOLY.
    if path_type.contains(PathType::NOPATH) {
        ConfusedPathResult::NoPath
    } else if path_type.contains(PathType::SHORTCUT) {
        ConfusedPathResult::Shortcut
    } else if path_type.intersects(PathType::FARFROMPOLY) {
        ConfusedPathResult::FarFromPoly
    } else {
        ConfusedPathResult::Success
    }
}

fn fleeing_path_result_from_path_type_like_cpp(path_type: PathType) -> FleeingPathResult {
    // C++ `FleeingMovementGenerator.cpp:168-170`: reject NOPATH, SHORTCUT, and FARFROMPOLY.
    if path_type.contains(PathType::NOPATH) {
        FleeingPathResult::NoPath
    } else if path_type.contains(PathType::SHORTCUT) {
        FleeingPathResult::Shortcut
    } else if path_type.intersects(PathType::FARFROMPOLY) {
        FleeingPathResult::FarFromPoly
    } else {
        FleeingPathResult::Success
    }
}

fn random_cc_delay_ms_like_cpp(roll: f32, min_ms: i32, max_ms: i32) -> i32 {
    let span = (max_ms - min_ms).max(0) as f32;
    min_ms + (roll.clamp(0.0, 1.0) * span) as i32
}

impl CreatureMovementLikeCpp<'_> {
    /// Clamps a CC destination onto the real terrain/VMap/dynamic-GO surface
    /// (both uphill and downhill) mirroring C++ `WorldObject::UpdateAllowedPositionZ`
    /// (`Object.cpp:1373-1431`) and the grid-height fallback in
    /// `WorldObject::MovePositionToFirstCollision` (`Object.cpp:3556-3575`).
    fn clamp_cc_destination_z_like_cpp(
        &self,
        point: Position,
        terrain: Option<&LiveTerrainHeights>,
    ) -> Position {
        let Some(terrain) = terrain else {
            return point;
        };
        let map_id = self.map_id();
        let instance_id = self.instance_id();
        let probe_z = point.z + Z_OFFSET_FIND_HEIGHT;
        let mut ground = terrain.map_height_like_cpp(
            map_id,
            instance_id,
            point.x,
            point.y,
            probe_z,
            true,
            DEFAULT_HEIGHT_SEARCH,
            self.phase_shift(),
        );
        if ground <= INVALID_HEIGHT {
            let grid_ground = terrain.grid_height_like_cpp(map_id, point.x, point.y);
            if grid_ground > INVALID_HEIGHT
                && (grid_ground - point.z).abs() <= DEFAULT_HEIGHT_SEARCH
            {
                ground = grid_ground;
            }
        }
        let z = allowed_position_z_from_ground_like_cpp(
            true,
            ground,
            point.z,
            self.allowed_position_z_caps_like_cpp(),
        );
        Position::new(point.x, point.y, z, point.orientation)
    }

    fn launch_cc_spline_with_path_like_cpp(
        &mut self,
        destination: Position,
        detour_path: Option<&DetourPolyPath>,
        terrain: Option<&LiveTerrainHeights>,
        walk: bool,
    ) -> ChaseTickOutcomeLikeCpp {
        if let Some(detour_path) = detour_path {
            let path_type = path_type_from_detour_like_cpp(detour_path.point_path.path_type);
            if !path_type.contains(PathType::NOT_USING_PATH) {
                let path = self.path_generator_from_detour_for_creature_like_cpp(
                    destination,
                    detour_path,
                    false,
                    terrain,
                );
                if path
                    .path_type()
                    .intersects(PathType::NOPATH | PathType::SHORTCUT | PathType::FARFROMPOLY)
                {
                    return ChaseTickOutcomeLikeCpp::Idle;
                }
                let points = path.path_points().to_vec();
                let Some(dst) = points.last().copied() else {
                    return ChaseTickOutcomeLikeCpp::Idle;
                };
                let spline_id = self.spline_id().saturating_add(1);
                let mut init = MoveSplineInit::new(spline_id);
                init.set_walk(walk);
                init.move_by_path(points, 0);
                return match self.launch_move_spline_init_like_cpp(&mut init, dst) {
                    Some((from, spline)) => ChaseTickOutcomeLikeCpp::Launched(from, spline),
                    None => ChaseTickOutcomeLikeCpp::Idle,
                };
            }
        }

        let spline_id = self.spline_id().saturating_add(1);
        let mut init = MoveSplineInit::new(spline_id);
        init.set_walk(walk);
        init.move_to(destination);
        match self.launch_move_spline_init_like_cpp(&mut init, destination) {
            Some((from, spline)) => ChaseTickOutcomeLikeCpp::Launched(from, spline),
            None => ChaseTickOutcomeLikeCpp::Idle,
        }
    }

    /// Drives `ConfusedMovementGenerator<Creature>` for one tick with terrain Z
    /// clamping, VMap/dynamic-GO LOS verification (`ConfusedMovementGenerator.cpp:96`),
    /// and Detour navmesh pathfinding (`ConfusedMovementGenerator.cpp:103-124`).
    pub fn step_runtime_confused_movement_like_cpp(
        &mut self,
        diff_ms: u32,
        should_try_pathfinding: bool,
        terrain: Option<&LiveTerrainHeights>,
        mut resolve_path: impl FnMut(CreaturePathQueryLikeCpp) -> Option<DetourPolyPath>,
    ) -> ChaseTickOutcomeLikeCpp {
        self.creature
            .runtime_like_cpp_mut()
            .active_fleeing_generator = None;
        self.creature
            .unit_mut()
            .clear_unit_state(UnitState::FLEEING_MOVE.bits());

        let pos = self.position();
        let owner_alive = self.is_alive();
        let spline_finalized = self.movement_finished();
        let movement_prevented_by_casting = self
            .creature
            .unit()
            .has_unit_state(UnitState::CASTING.bits());

        let mut mov_gen = self
            .creature
            .runtime_like_cpp_mut()
            .active_confused_generator
            .take()
            .unwrap_or_else(ConfusedMovementGenerator::new);
        let needs_init = mov_gen.reference() == Position::new(0.0, 0.0, 0.0, 0.0)
            && mov_gen.set_confused_flag_calls == 0;
        if needs_init {
            let init_snapshot = ConfusedUnitSnapshot {
                owner_position: pos,
                owner_alive,
                can_move: true,
                movement_prevented_by_casting,
                move_spline_finalized: spline_finalized,
                has_los_to_destination: true,
                path_result: ConfusedPathResult::Success,
                travel_time_ms: 0,
                random_delay_ms: CONFUSED_RANDOM_DELAY_MIN_MS_LIKE_CPP,
                random_distance_roll: 0.0,
                random_angle_roll: 0.0,
            };
            let _ = mov_gen.initialize_like_cpp(true, init_snapshot);
        }

        let speed_update_pending = mov_gen.has_flag(MovementGeneratorFlags::SPEED_UPDATE_PENDING);
        let should_set_location = owner_alive
            && !movement_prevented_by_casting
            && ((speed_update_pending && !spline_finalized)
                || (mov_gen.timer_ms().saturating_sub(diff_ms as i32) <= 0 && spline_finalized));

        let mut dist_roll = 0.0_f32;
        let mut angle_roll = 0.0_f32;
        let mut has_los = true;
        let mut path_result = ConfusedPathResult::Success;
        let mut clamped_destination = pos;
        let mut detour_path: Option<DetourPolyPath> = None;
        let mut travel_time_ms = CONFUSED_RANDOM_DELAY_MIN_MS_LIKE_CPP;
        let mut random_delay_ms = CONFUSED_RANDOM_DELAY_MIN_MS_LIKE_CPP;

        if should_set_location {
            // Preserve the first two RNG draws (`dist_roll`, `angle_roll`) in exact
            // order so seeded deterministic movement tests remain reproducible.
            dist_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            angle_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            let delay_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            random_delay_ms = random_cc_delay_ms_like_cpp(
                delay_roll,
                CONFUSED_RANDOM_DELAY_MIN_MS_LIKE_CPP,
                CONFUSED_RANDOM_DELAY_MAX_MS_LIKE_CPP,
            );

            let raw_dest =
                compute_confused_destination_like_cpp(mov_gen.reference(), dist_roll, angle_roll)
                    .destination;
            clamped_destination = self.clamp_cc_destination_z_like_cpp(raw_dest, terrain);
            has_los = terrain.is_none_or(|t| {
                t.is_within_los_to_position_like_cpp(
                    self.map_id(),
                    self.creature.unit().world(),
                    clamped_destination,
                )
            });

            if has_los && should_try_pathfinding {
                let point_path_limit =
                    point_path_limit_for_distance_like_cpp(CONFUSED_PATH_LENGTH_LIMIT_LIKE_CPP);
                detour_path = resolve_path(CreaturePathQueryLikeCpp {
                    start: pos,
                    destination: clamped_destination,
                    point_path_limit,
                    force_destination: false,
                    filter_context: self.path_query_filter_context_like_cpp(),
                    owner: self.detour_owner_capabilities_like_cpp(),
                    previous_poly_refs: Vec::new(),
                });
                path_result = match detour_path.as_ref() {
                    Some(path) => confused_path_result_from_path_type_like_cpp(
                        path_type_from_detour_like_cpp(path.point_path.path_type),
                    ),
                    None => ConfusedPathResult::Failed,
                };
            }

            travel_time_ms =
                ((pos.distance(&clamped_destination) / self.walk_speed_like_cpp()) * 1000.0) as i32;
        }

        let snapshot = ConfusedUnitSnapshot {
            owner_position: pos,
            owner_alive,
            can_move: true,
            movement_prevented_by_casting,
            move_spline_finalized: spline_finalized,
            has_los_to_destination: has_los,
            path_result,
            travel_time_ms,
            random_delay_ms,
            random_distance_roll: dist_roll,
            random_angle_roll: angle_roll,
        };
        let action = mov_gen.update_like_cpp(true, diff_ms, snapshot);
        self.creature
            .runtime_like_cpp_mut()
            .active_confused_generator = Some(mov_gen);

        match action {
            ConfusedMovementAction::Launch(plan) => {
                let launched = self.launch_cc_spline_with_path_like_cpp(
                    clamped_destination,
                    detour_path.as_ref(),
                    terrain,
                    plan.walk,
                );
                if matches!(launched, ChaseTickOutcomeLikeCpp::Launched(..)) {
                    self.creature
                        .unit_mut()
                        .add_unit_state(UnitState::CONFUSED_MOVE.bits());
                }
                launched
            }
            ConfusedMovementAction::StopMoving => {
                self.creature
                    .unit_mut()
                    .clear_unit_state(UnitState::CONFUSED_MOVE.bits());
                match self.stop_move_spline_like_cpp() {
                    Some(stop) => ChaseTickOutcomeLikeCpp::Stopped(stop),
                    None => ChaseTickOutcomeLikeCpp::Idle,
                }
            }
            ConfusedMovementAction::RetryAfterLosFailure { .. }
            | ConfusedMovementAction::RetryAfterPathFailure { .. }
            | ConfusedMovementAction::Continue
            | ConfusedMovementAction::Finished => ChaseTickOutcomeLikeCpp::Idle,
        }
    }

    /// Drives `FleeingMovementGenerator<Creature>` for one tick with terrain Z
    /// clamping, VMap/dynamic-GO LOS verification (`FleeingMovementGenerator.cpp:155`),
    /// and Detour navmesh pathfinding (`FleeingMovementGenerator.cpp:161-182`).
    pub fn step_runtime_fleeing_movement_like_cpp(
        &mut self,
        diff_ms: u32,
        fear_caster: ObjectGuid,
        source_pos: Option<Position>,
        should_try_pathfinding: bool,
        terrain: Option<&LiveTerrainHeights>,
        mut resolve_path: impl FnMut(CreaturePathQueryLikeCpp) -> Option<DetourPolyPath>,
    ) -> ChaseTickOutcomeLikeCpp {
        self.creature
            .runtime_like_cpp_mut()
            .active_confused_generator = None;
        self.creature
            .unit_mut()
            .clear_unit_state(UnitState::CONFUSED_MOVE.bits());

        let pos = self.position();
        let owner_alive = self.is_alive();
        let spline_finalized = self.movement_finished();
        let movement_prevented_by_casting = self
            .creature
            .unit()
            .has_unit_state(UnitState::CASTING.bits());

        let mut mov_gen = self
            .creature
            .runtime_like_cpp_mut()
            .active_fleeing_generator
            .take()
            .unwrap_or_else(|| FleeingMovementGenerator::new(fear_caster));
        let needs_init = mov_gen.set_fleeing_flag_calls == 0;
        let speed_update_pending = mov_gen.has_flag(MovementGeneratorFlags::SPEED_UPDATE_PENDING);
        let should_set_location = owner_alive
            && !movement_prevented_by_casting
            && (needs_init
                || (speed_update_pending && !spline_finalized)
                || (mov_gen.timer_ms().saturating_sub(diff_ms as i32) <= 0 && spline_finalized));

        let mut random = FleeingRandomInputs::default();
        let mut has_los = true;
        let mut path_result = FleeingPathResult::Success;
        let mut clamped_destination = pos;
        let mut detour_path: Option<DetourPolyPath> = None;
        let mut travel_time_ms = 1_500_i32;
        let mut random_delay_ms = FLEEING_RANDOM_DELAY_MIN_MS_LIKE_CPP;

        if should_set_location {
            let angle_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            let dist_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            let offset_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            let delay_roll = self
                .creature
                .runtime_like_cpp_mut()
                .next_unit_roll_like_cpp() as f32;
            random = FleeingRandomInputs {
                fallback_angle: angle_roll * std::f32::consts::TAU,
                // Matches C++ `FleeingMovementGenerator::GetPoint` (`0.4..1.3` near,
                // `0.4..1.0` far, `0.6..1.2` quiet).
                distance_factor: 0.4 + dist_roll * 0.6,
                angle_offset: (offset_roll * 2.0 - 1.0) * std::f32::consts::FRAC_PI_4,
                quiet_angle: angle_roll * std::f32::consts::TAU,
            };
            random_delay_ms = random_cc_delay_ms_like_cpp(
                delay_roll,
                FLEEING_RANDOM_DELAY_MIN_MS_LIKE_CPP,
                FLEEING_RANDOM_DELAY_MAX_MS_LIKE_CPP,
            );

            let raw_dest = compute_flee_destination_like_cpp(pos, source_pos, random).destination;
            clamped_destination = self.clamp_cc_destination_z_like_cpp(raw_dest, terrain);
            has_los = terrain.is_none_or(|t| {
                t.is_within_los_to_position_like_cpp(
                    self.map_id(),
                    self.creature.unit().world(),
                    clamped_destination,
                )
            });

            if has_los && should_try_pathfinding {
                let point_path_limit =
                    point_path_limit_for_distance_like_cpp(FLEEING_PATH_LENGTH_LIMIT_LIKE_CPP);
                detour_path = resolve_path(CreaturePathQueryLikeCpp {
                    start: pos,
                    destination: clamped_destination,
                    point_path_limit,
                    force_destination: false,
                    filter_context: self.path_query_filter_context_like_cpp(),
                    owner: self.detour_owner_capabilities_like_cpp(),
                    previous_poly_refs: Vec::new(),
                });
                path_result = match detour_path.as_ref() {
                    Some(path) => fleeing_path_result_from_path_type_like_cpp(
                        path_type_from_detour_like_cpp(path.point_path.path_type),
                    ),
                    None => FleeingPathResult::Failed,
                };
            }

            travel_time_ms =
                ((pos.distance(&clamped_destination) / self.run_speed_like_cpp()) * 1000.0) as i32;
        }

        let snapshot = FleeingUnitSnapshot {
            owner_position: pos,
            owner_alive,
            can_move: true,
            movement_prevented_by_casting,
            move_spline_finalized: spline_finalized,
            has_los_to_destination: has_los,
            path_result,
            travel_time_ms,
            random_delay_ms,
            flee_target_position: source_pos,
            random,
        };
        let action = if needs_init {
            mov_gen.initialize_like_cpp(true, snapshot)
        } else {
            mov_gen.update_like_cpp(true, diff_ms, snapshot)
        };
        self.creature
            .runtime_like_cpp_mut()
            .active_fleeing_generator = Some(mov_gen);

        match action {
            FleeingMovementAction::Launch(plan) => {
                let launched = self.launch_cc_spline_with_path_like_cpp(
                    clamped_destination,
                    detour_path.as_ref(),
                    terrain,
                    plan.walk,
                );
                if matches!(launched, ChaseTickOutcomeLikeCpp::Launched(..)) {
                    self.creature
                        .unit_mut()
                        .add_unit_state(UnitState::FLEEING_MOVE.bits());
                }
                launched
            }
            FleeingMovementAction::StopMoving => {
                self.creature
                    .unit_mut()
                    .clear_unit_state(UnitState::FLEEING_MOVE.bits());
                match self.stop_move_spline_like_cpp() {
                    Some(stop) => ChaseTickOutcomeLikeCpp::Stopped(stop),
                    None => ChaseTickOutcomeLikeCpp::Idle,
                }
            }
            FleeingMovementAction::RetryAfterLosFailure { .. }
            | FleeingMovementAction::RetryAfterPathFailure { .. }
            | FleeingMovementAction::Continue
            | FleeingMovementAction::Finished => ChaseTickOutcomeLikeCpp::Idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use wow_core::guid::HighGuid;
    use wow_entities::{
        CREATURE_NOPATH_EVADE_TIME_MS, CreatureRuntimeAction, CreatureRuntimeEvadeReason,
        CreatureRuntimeUpdateContext,
    };
    use wow_map::{
        SharedStaticVMapLineOfSightProvider, StaticVMapLineOfSightProvider, VMapLineOfSightQuery,
    };
    use wow_movement::{
        CONFUSED_LOS_RETRY_MS_LIKE_CPP, CONFUSED_PATH_RETRY_MS_LIKE_CPP,
        FLEEING_LOS_RETRY_MS_LIKE_CPP, FLEEING_PATH_RETRY_MS_LIKE_CPP,
    };
    use wow_recastdetour::{DetourPathType, DetourPointPath};

    use super::*;
    use crate::creature_projection::new_runtime_creature_like_cpp;

    #[derive(Debug)]
    struct MockVMapLosAndHeight {
        los: bool,
        height: f32,
        los_calls: AtomicUsize,
    }

    impl MockVMapLosAndHeight {
        fn new(los: bool, height: f32) -> Self {
            Self {
                los,
                height,
                los_calls: AtomicUsize::new(0),
            }
        }
    }

    impl StaticVMapLineOfSightProvider for MockVMapLosAndHeight {
        fn is_in_line_of_sight(&self, _query: VMapLineOfSightQuery) -> bool {
            self.los_calls.fetch_add(1, Ordering::Relaxed);
            self.los
        }

        fn get_height(
            &self,
            _map_id: u32,
            _x: f32,
            _y: f32,
            _z: f32,
            _max_search_dist: f32,
        ) -> f32 {
            self.height
        }
    }

    fn test_creature_at(counter: i64, pos: Position) -> Creature {
        let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1, counter);
        new_runtime_creature_like_cpp(guid, 1, pos, 500, 10, 5, 10, 20.0, 100, 14, 0, 0)
    }

    fn detour_path(points: Vec<[f32; 3]>, path_type: DetourPathType) -> DetourPolyPath {
        let actual_end = points.last().copied().unwrap_or([0.0, 0.0, 0.0]);
        DetourPolyPath {
            poly_refs: vec![1, 2],
            point_path: DetourPointPath {
                points,
                actual_end,
                path_type,
            },
            start_far_from_poly: false,
            end_far_from_poly: false,
        }
    }

    fn test_terrain_with_vmap(provider: Arc<MockVMapLosAndHeight>) -> LiveTerrainHeights {
        let shared: SharedStaticVMapLineOfSightProvider = provider;
        LiveTerrainHeights::new_with_static_vmap_line_of_sight(std::env::temp_dir(), shared)
    }

    #[test]
    fn chase_unreachable_syncs_cannot_reach_target_and_evades_on_nopath_timeout_like_cpp() {
        let victim = ObjectGuid::create_player(1, 77_001);
        let mut creature = test_creature_at(77_001, Position::new(10.0, 10.0, 0.0, 0.0));
        creature.set_ai_home_position(Position::new(10.0, 10.0, 0.0, 0.0));
        creature.enter_combat(victim);
        assert!(!creature.cannot_reach_target());

        let unreachable_target = ChaseTargetSnapshotLikeCpp {
            guid: victim,
            position: Position::new(40.0, 10.0, 15.0, 0.0),
            combat_reach: 1.5,
            in_world: true,
            in_water: Some(false),
        };

        // 1. Detour query failure / NOPATH must set Creature::cannot_reach_target (C++ ChaseMovementGenerator.cpp:200).
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature)
            .update_runtime_chase_movement_like_cpp(100, unreachable_target, true, None, |_| None);
        assert_eq!(outcome, ChaseTickOutcomeLikeCpp::Idle);
        assert!(
            creature.cannot_reach_target(),
            "NOPATH chase failure must sync cannot_reach_target=true onto Creature"
        );
        assert!(
            creature.is_evading_attacks_like_cpp(),
            "unreachable creature must evade incoming attacks like C++ CanNotReachTarget()"
        );

        // 2. While cannot_reach_target stays true, runtime_update_plan reaches CREATURE_NOPATH_EVADE_TIME_MS and evades.
        let half = CREATURE_NOPATH_EVADE_TIME_MS / 2;
        let ctx = CreatureRuntimeUpdateContext {
            is_engaged: true,
            cannot_reach_target: creature.cannot_reach_target(),
            ..CreatureRuntimeUpdateContext::default()
        };
        let mid_plan = creature.runtime_update_plan(half, 1_000, ctx);
        assert!(!mid_plan.contains(CreatureRuntimeAction::Evade(
            CreatureRuntimeEvadeReason::NoPath
        )));
        let evade_plan = creature.runtime_update_plan(CREATURE_NOPATH_EVADE_TIME_MS, 1_005, ctx);
        assert!(evade_plan.contains(CreatureRuntimeAction::Evade(
            CreatureRuntimeEvadeReason::NoPath
        )));

        // 3. Target moves back to a reachable position -> successful path clears cannot_reach_target (C++ :209).
        let reachable_target = ChaseTargetSnapshotLikeCpp {
            guid: victim,
            position: Position::new(25.0, 10.0, 0.0, 0.0),
            combat_reach: 1.5,
            in_world: true,
            in_water: Some(false),
        };
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature)
            .update_runtime_chase_movement_like_cpp(100, reachable_target, true, None, |q| {
                Some(detour_path(
                    vec![
                        [q.start.x, q.start.y, q.start.z],
                        [q.destination.x, q.destination.y, q.destination.z],
                    ],
                    DetourPathType::NORMAL,
                ))
            });
        assert!(matches!(outcome, ChaseTickOutcomeLikeCpp::Launched(..)));
        assert!(
            !creature.cannot_reach_target(),
            "successful chase path must clear cannot_reach_target on Creature"
        );
        assert!(!creature.is_evading_attacks_like_cpp());

        // 4. Inaccessible target (water target for non-swimming creature) sets cannot_reach_target (C++ :164).
        creature.set_swim_allowed_runtime_like_cpp(false);
        let mut flags = creature.unit().unit_flags_like_cpp();
        flags.remove(wow_constants::unit::UnitFlags::CAN_SWIM);
        creature.unit_mut().set_unit_flags_like_cpp(flags);
        assert!(!creature.can_enter_water_like_cpp());
        let water_target = ChaseTargetSnapshotLikeCpp {
            guid: victim,
            position: Position::new(30.0, 10.0, 0.0, 0.0),
            combat_reach: 1.5,
            in_world: true,
            in_water: Some(true),
        };
        let _ = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature)
            .update_runtime_chase_movement_like_cpp(100, water_target, true, None, |_| {
                panic!("inaccessible target must not run pathfinding")
            });
        assert!(creature.cannot_reach_target());

        // 5. Finalizing chase or starting Home evade clears cannot_reach_target (C++ :258, CreatureAI.cpp:318).
        let _ = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature)
            .finalize_runtime_chase_movement_like_cpp();
        assert!(!creature.cannot_reach_target());

        creature.set_cannot_reach_target_like_cpp(true);
        let _ = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature)
            .update_runtime_home_movement_like_cpp(false, None, |_| None);
        assert!(!creature.cannot_reach_target());
    }

    #[test]
    fn confused_cc_respects_vmap_los_clamps_z_and_rejects_bad_detour_paths_like_cpp() {
        // 1. Blocked VMap LOS prevents confused movement and arms 200ms retry timer.
        let mut blocked = test_creature_at(77_002, Position::new(10.0, 10.0, 50.0, 0.0));
        blocked.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(1);
        let blocked_vmap = Arc::new(MockVMapLosAndHeight::new(false, 42.5));
        let blocked_terrain = test_terrain_with_vmap(Arc::clone(&blocked_vmap));
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut blocked)
            .step_runtime_confused_movement_like_cpp(100, true, Some(&blocked_terrain), |_| {
                panic!("LOS-blocked confused destination must not query Detour")
            });
        assert_eq!(outcome, ChaseTickOutcomeLikeCpp::Idle);
        assert!(blocked_vmap.los_calls.load(Ordering::Relaxed) >= 1);
        assert!(
            !blocked
                .unit()
                .has_unit_state(UnitState::CONFUSED_MOVE.bits())
        );
        assert_eq!(
            blocked
                .runtime_like_cpp()
                .active_confused_generator
                .as_ref()
                .expect("confused generator")
                .timer_ms(),
            CONFUSED_LOS_RETRY_MS_LIKE_CPP
        );

        // 2. Clear VMap LOS clamps destination Z onto VMap ground height (42.5 instead of flat 50.0).
        let mut clamped = test_creature_at(77_003, Position::new(10.0, 10.0, 50.0, 0.0));
        clamped.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(1);
        let clear_vmap = Arc::new(MockVMapLosAndHeight::new(true, 42.5));
        let clear_terrain = test_terrain_with_vmap(Arc::clone(&clear_vmap));
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut clamped)
            .step_runtime_confused_movement_like_cpp(100, false, Some(&clear_terrain), |_| None);
        let ChaseTickOutcomeLikeCpp::Launched(_from, spline) = outcome else {
            panic!("expected confused launch with clear LOS, got {outcome:?}");
        };
        let final_dest = spline
            .final_destination()
            .expect("confused spline final destination");
        assert!(
            (final_dest.z - 42.5).abs() < 0.01,
            "confused destination Z must clamp to terrain/VMap height 42.5, got {}",
            final_dest.z
        );
        assert!(
            clamped
                .unit()
                .has_unit_state(UnitState::CONFUSED_MOVE.bits())
        );

        // 3. Detour NOPATH / SHORTCUT rejects launch and arms 100ms path retry timer.
        let mut nopath = test_creature_at(77_004, Position::new(10.0, 10.0, 50.0, 0.0));
        nopath.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(1);
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut nopath)
            .step_runtime_confused_movement_like_cpp(100, true, Some(&clear_terrain), |q| {
                Some(detour_path(
                    vec![
                        [q.start.x, q.start.y, q.start.z],
                        [q.destination.x, q.destination.y, q.destination.z],
                    ],
                    DetourPathType::SHORTCUT,
                ))
            });
        assert_eq!(outcome, ChaseTickOutcomeLikeCpp::Idle);
        assert!(
            !nopath
                .unit()
                .has_unit_state(UnitState::CONFUSED_MOVE.bits())
        );
        assert_eq!(
            nopath
                .runtime_like_cpp()
                .active_confused_generator
                .as_ref()
                .expect("confused generator")
                .timer_ms(),
            CONFUSED_PATH_RETRY_MS_LIKE_CPP
        );
    }

    #[test]
    fn fleeing_cc_respects_vmap_los_clamps_z_and_follows_detour_path_like_cpp() {
        let caster = ObjectGuid::create_player(1, 77_005);
        let caster_pos = Some(Position::new(0.0, 10.0, 20.0, 0.0));

        // 1. Blocked VMap LOS prevents fleeing through wall and arms 200ms retry timer.
        let mut blocked = test_creature_at(77_005, Position::new(10.0, 10.0, 20.0, 0.0));
        blocked.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(7);
        let blocked_vmap = Arc::new(MockVMapLosAndHeight::new(false, 18.0));
        let blocked_terrain = test_terrain_with_vmap(Arc::clone(&blocked_vmap));
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut blocked)
            .step_runtime_fleeing_movement_like_cpp(
                100,
                caster,
                caster_pos,
                true,
                Some(&blocked_terrain),
                |_| panic!("LOS-blocked flee destination must not query Detour"),
            );
        assert_eq!(outcome, ChaseTickOutcomeLikeCpp::Idle);
        assert!(blocked_vmap.los_calls.load(Ordering::Relaxed) >= 1);
        assert!(
            !blocked
                .unit()
                .has_unit_state(UnitState::FLEEING_MOVE.bits())
        );
        assert_eq!(
            blocked
                .runtime_like_cpp()
                .active_fleeing_generator
                .as_ref()
                .expect("fleeing generator")
                .timer_ms(),
            FLEEING_LOS_RETRY_MS_LIKE_CPP
        );

        // 2. Detour NOPATH rejects launch and arms 100ms retry timer.
        let clear_vmap = Arc::new(MockVMapLosAndHeight::new(true, 18.0));
        let clear_terrain = test_terrain_with_vmap(Arc::clone(&clear_vmap));
        let mut nopath = test_creature_at(77_006, Position::new(10.0, 10.0, 20.0, 0.0));
        nopath.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(7);
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut nopath)
            .step_runtime_fleeing_movement_like_cpp(
                100,
                caster,
                caster_pos,
                true,
                Some(&clear_terrain),
                |_| None,
            );
        assert_eq!(outcome, ChaseTickOutcomeLikeCpp::Idle);
        assert!(!nopath.unit().has_unit_state(UnitState::FLEEING_MOVE.bits()));
        assert_eq!(
            nopath
                .runtime_like_cpp()
                .active_fleeing_generator
                .as_ref()
                .expect("fleeing generator")
                .timer_ms(),
            FLEEING_PATH_RETRY_MS_LIKE_CPP
        );

        // 3. Clear LOS + valid multi-point Detour path launches navmesh spline at ground Z.
        let mut fleeing = test_creature_at(77_007, Position::new(10.0, 10.0, 20.0, 0.0));
        fleeing.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(7);
        let mut observed_query_z = None;
        let outcome = CreatureMovementLikeCpp::canonical_like_cpp(&mut fleeing)
            .step_runtime_fleeing_movement_like_cpp(
                100,
                caster,
                caster_pos,
                true,
                Some(&clear_terrain),
                |q| {
                    observed_query_z = Some(q.destination.z);
                    Some(detour_path(
                        vec![[10.0, 10.0, 20.0], [16.0, 14.0, 19.0], [22.0, 10.0, 18.0]],
                        DetourPathType::NORMAL,
                    ))
                },
            );
        assert!(
            observed_query_z.is_some_and(|z| (z - 18.0).abs() < 0.01),
            "Detour flee query destination Z must be terrain-clamped to 18.0, got {observed_query_z:?}"
        );
        let ChaseTickOutcomeLikeCpp::Launched(_from, spline) = outcome else {
            panic!("expected fleeing launch with valid Detour path, got {outcome:?}");
        };
        assert!(
            fleeing
                .unit()
                .has_unit_state(UnitState::FLEEING_MOVE.bits())
        );
        let final_dest = spline
            .final_destination()
            .expect("fleeing spline final destination");
        assert!((final_dest.x - 22.0).abs() < 0.01);
        assert!((final_dest.z - 18.0).abs() < 0.01);
    }
}
