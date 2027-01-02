//! Wave 3 item W3-7 regression scenarios:
//! - Creature aggro VMap LOS gating (`Creature::CanStartAttack` / `IsWithinLOSInMap`)
//! - Fear & Confuse CC movement terrain Z clamping and VMap LOS gating
//! - Unreachable chase -> `Creature::cannot_reach_target` sync

use std::sync::atomic::{AtomicUsize, Ordering};

use wow_map::{
    SharedStaticVMapLineOfSightProvider, StaticVMapLineOfSightProvider, VMapLineOfSightQuery,
};
use wow_world_core::creature_movement::{ChaseTargetSnapshotLikeCpp, CreatureMovementLikeCpp};
use wow_world_core::terrain::LiveTerrainHeights;

use super::*;

#[derive(Debug)]
struct TestVMapProvider {
    los: bool,
    height: f32,
    los_calls: AtomicUsize,
}

impl TestVMapProvider {
    fn new(los: bool, height: f32) -> Self {
        Self {
            los,
            height,
            los_calls: AtomicUsize::new(0),
        }
    }
}

impl StaticVMapLineOfSightProvider for TestVMapProvider {
    fn is_in_line_of_sight(&self, _query: VMapLineOfSightQuery) -> bool {
        self.los_calls.fetch_add(1, Ordering::Relaxed);
        self.los
    }

    fn get_height(&self, _map_id: u32, _x: f32, _y: f32, _z: f32, _max_search_dist: f32) -> f32 {
        self.height
    }
}

fn terrain_with_vmap(provider: Arc<TestVMapProvider>) -> LiveTerrainHeights {
    let shared: SharedStaticVMapLineOfSightProvider = provider;
    LiveTerrainHeights::new_with_static_vmap_line_of_sight(std::env::temp_dir(), shared)
}

#[test]
fn creature_aggro_blocked_by_vmap_los_and_allowed_when_clear_or_unloaded_like_cpp() {
    let player_guid = ObjectGuid::create_player(1, 970_001);
    let mut candidate = aggro_candidate_like_cpp(player_guid, Position::new(13.0, 10.0, 0.0, 0.0));
    candidate.player_level = 2;

    // 1. Blocked VMap LOS prevents proximity aggro through walls/floors.
    let mgr_blocked = shared_map_manager();
    let mob_blocked = test_creature_guid(970_001);
    {
        let mut guard = mgr_blocked.lock().unwrap();
        guard.create_world_map(0, 0);
        assert!(guard.add_creature(0, 0, make_test_world_creature(mob_blocked)));
    }
    let blocked_vmap = Arc::new(TestVMapProvider::new(false, 0.0));
    let blocked_terrain = terrain_with_vmap(Arc::clone(&blocked_vmap));
    let out_blocked = run_canonical_creature_aggro_phase_with_terrain_for_test_like_cpp(
        &mgr_blocked,
        Some(&blocked_terrain),
        std::slice::from_ref(&candidate),
        aggro_hostile_config_like_cpp(),
    );
    assert_eq!(
        out_blocked.aggro_starts, 0,
        "creature behind a solid wall/floor must not aggro player"
    );
    assert!(
        blocked_vmap.los_calls.load(Ordering::Relaxed) >= 1,
        "aggro scan must consult VMap LOS when candidate is in aggro range"
    );

    // 2. Clear VMap LOS allows aggro normally.
    let clear_vmap = Arc::new(TestVMapProvider::new(true, 0.0));
    let clear_terrain = terrain_with_vmap(Arc::clone(&clear_vmap));
    let out_clear = run_canonical_creature_aggro_phase_with_terrain_for_test_like_cpp(
        &mgr_blocked,
        Some(&clear_terrain),
        std::slice::from_ref(&candidate),
        aggro_hostile_config_like_cpp(),
    );
    assert_eq!(out_clear.aggro_starts, 1);
    assert!(clear_vmap.los_calls.load(Ordering::Relaxed) >= 1);

    // 3. No VMap loaded (`terrain = None` or `LiveTerrainHeights::new` without provider) preserves fallback.
    let mgr_no_vmap = shared_map_manager();
    let mob_no_vmap = test_creature_guid(970_002);
    {
        let mut guard = mgr_no_vmap.lock().unwrap();
        guard.create_world_map(0, 0);
        assert!(guard.add_creature(0, 0, make_test_world_creature(mob_no_vmap)));
    }
    let unloaded_terrain = LiveTerrainHeights::new(std::env::temp_dir());
    let out_unloaded = run_canonical_creature_aggro_phase_with_terrain_for_test_like_cpp(
        &mgr_no_vmap,
        Some(&unloaded_terrain),
        &[candidate],
        aggro_hostile_config_like_cpp(),
    );
    assert_eq!(
        out_unloaded.aggro_starts, 1,
        "unloaded map VMap must fall back to clear LOS like C++"
    );
}

#[test]
fn step_creature_movement_cc_respects_terrain_los_and_ground_z_like_cpp() {
    let guid = test_creature_guid(970_003);
    let player_guid = ObjectGuid::create_player(1, 970_003);
    let mmap_cfg = MMapRuntimeConfigLikeCpp {
        enabled: false,
        ..Default::default()
    };
    let chase_snap = Some(ChaseTargetSnapshotLikeCpp {
        guid: player_guid,
        position: Position::new(0.0, 10.0, 50.0, 0.0),
        combat_reach: 1.5,
        in_world: true,
        in_water: Some(false),
    });

    // Blocked VMap LOS prevents Fear spline launch through walls.
    let mut mob_blocked = make_test_world_creature(guid);
    mob_blocked.set_ai_position(Position::new(10.0, 10.0, 50.0, 0.0));
    mob_blocked
        .runtime_like_cpp_mut()
        .seed_runtime_rng_like_cpp(3);
    mob_blocked
        .unit_mut()
        .add_unit_state(UnitState::FLEEING.bits());
    let blocked_vmap = Arc::new(TestVMapProvider::new(false, 32.0));
    let blocked_terrain = terrain_with_vmap(Arc::clone(&blocked_vmap));
    let pkt = {
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(&mut mob_blocked);
        step_creature_movement_on_view_like_cpp(
            &mut view,
            guid,
            &mmap_cfg,
            None,
            &|_| None,
            Some(&blocked_terrain),
            chase_snap,
            100,
        )
    };
    assert!(
        pkt.is_none(),
        "feared creature must not launch through blocked LOS"
    );
    assert!(
        !mob_blocked
            .unit()
            .has_unit_state(UnitState::FLEEING_MOVE.bits())
    );

    // Clear VMap LOS clamps Fear destination onto ground height 32.0 instead of flat 50.0.
    let mut mob_clear = make_test_world_creature(guid);
    mob_clear.set_ai_position(Position::new(10.0, 10.0, 50.0, 0.0));
    mob_clear
        .runtime_like_cpp_mut()
        .seed_runtime_rng_like_cpp(3);
    mob_clear
        .unit_mut()
        .add_unit_state(UnitState::FLEEING.bits());
    let clear_vmap = Arc::new(TestVMapProvider::new(true, 32.0));
    let clear_terrain = terrain_with_vmap(Arc::clone(&clear_vmap));
    let pkt = {
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(&mut mob_clear);
        step_creature_movement_on_view_like_cpp(
            &mut view,
            guid,
            &mmap_cfg,
            None,
            &|_| None,
            Some(&clear_terrain),
            chase_snap,
            100,
        )
    };
    assert!(
        pkt.is_some(),
        "feared creature with clear LOS must emit MonsterMove"
    );
    assert!(
        mob_clear
            .unit()
            .has_unit_state(UnitState::FLEEING_MOVE.bits())
    );
    let target_z = mob_clear
        .ai_ownership()
        .move_target
        .expect("flee move target")
        .z;
    assert!(
        (target_z - 32.0).abs() < 0.01,
        "feared move target Z must clamp to ground height 32.0, got {target_z}"
    );
}
