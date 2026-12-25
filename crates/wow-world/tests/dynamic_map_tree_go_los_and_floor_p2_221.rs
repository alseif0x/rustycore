// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.221 integration tests:
//! 1. `DynamicMapTree` / `GameObjectModel` binary `GameObjectModels.dtree` parsing,
//!    quaternion rotation + scale bounding boxes, `LINEOFSIGHT_CHECK_GOBJECT` LoS
//!    blocking/clearing (`GoState::Ready` vs `Active`, `PhaseShift` mismatch, despawn,
//!    `LineOfSightOptions::STATIC_ONLY`, `CheckGameObjectLoS = false`, instance isolation).
//! 2. `Map::GetGameObjectFloor` (`floor_z` / `gameobject_floor_like_cpp`),
//!    `Map::GetHeight = max(GetStaticHeight, GetGameObjectFloor)`, and
//!    `DynamicMapTree::getObjectHitPos` (`dynamic_object_hit_pos_like_cpp`).
//! 3. Dynamic WMO `GameObjectModel` merge in `full_terrain_status_for_phase_like_cpp`
//!    (`WMOAreaTable.db2`, indoors/outdoors, WMO liquid, phase-scoped fallback).
//! 4. End-to-end canonical `Map` `GameObject` sync (`sync_canonical_gameobjects_to_dynamic_tree_like_cpp`)
//!    across door open/close/despawn and 200ms BVH balance ticks.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use wow_constants::{TypeId, TypeMask};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::area::{AreaTableEntry, AreaTableStore};
use wow_data::maps_world::{
    LiquidTypeEntry, LiquidTypeStore, WmoAreaTableEntry, WmoAreaTableLookupLikeCpp,
};
use wow_entities::{
    GAMEOBJECT_TYPE_DOOR, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectTemplateLifecycleRecord, GoState, LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
    LineOfSightOptions, LootState, MAX_GAMEOBJECT_DATA, MapObjectRecord, PhaseShift, WorldObject,
    WorldObjectHeightQuery, Z_LIQUID_STATUS_IN_WATER_LIKE_CPP, Z_LIQUID_STATUS_NO_WATER_LIKE_CPP,
};
use wow_map::map::MapWorldObjectEnvironment;
use wow_map::vmap::{
    CHECK_TREE_PERIOD_MS_LIKE_CPP, DynamicGameObjectSnapshotLikeCpp, StaticVMapManager, VMAP_MAGIC,
    Vec3,
};
use wow_map::{GridMapTerrain, VMAP_INVALID_HEIGHT_VALUE};
use wow_world::terrain::LiveTerrainHeights;
use wow_world_creature::sync_canonical_gameobjects_to_dynamic_tree_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rustycore-p2-221-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("maps")).expect("create maps dir");
        fs::create_dir_all(dir.join("vmaps")).expect("create vmaps dir");
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_vec3(buf: &mut Vec<u8>, v: Vec3) {
    buf.extend_from_slice(&v.x.to_le_bytes());
    buf.extend_from_slice(&v.y.to_le_bytes());
    buf.extend_from_slice(&v.z.to_le_bytes());
}

fn write_single_leaf_bih(buf: &mut Vec<u8>, low: Vec3, high: Vec3, objects: &[u32]) {
    write_vec3(buf, low);
    write_vec3(buf, high);
    buf.extend_from_slice(&3u32.to_le_bytes());
    for w in [3u32 << 30, objects.len() as u32, 0u32] {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    buf.extend_from_slice(&(objects.len() as u32).to_le_bytes());
    for &obj in objects {
        buf.extend_from_slice(&obj.to_le_bytes());
    }
}

/// Build a synthetic `.vmo` containing a vertical door wall on `x = 0` (`y in [-4, 4]`,
/// `z in [0, 8]`) AND a flat platform deck at `z = 8` (`x in [-4, 4]`, `y in [-4, 4]`).
fn build_door_and_platform_vmo(
    root_wmo_id: u32,
    group_wmo_id: u32,
    mogp_flags: u32,
    liquid_level: Option<(u32, f32)>,
) -> Vec<u8> {
    let low = Vec3::new(-4.0, -4.0, 0.0);
    let high = Vec3::new(4.0, 4.0, 12.0);
    let verts = [
        // Vertical wall at x = 0, y in [-4, 4], z in [0, 8]
        Vec3::new(0.0, -4.0, 0.0),
        Vec3::new(0.0, 4.0, 0.0),
        Vec3::new(0.0, 4.0, 8.0),
        Vec3::new(0.0, -4.0, 8.0),
        // Horizontal platform deck at z = 8, x in [-4, 4], y in [-4, 4]
        Vec3::new(-4.0, -4.0, 8.0),
        Vec3::new(4.0, -4.0, 8.0),
        Vec3::new(4.0, 4.0, 8.0),
        Vec3::new(-4.0, 4.0, 8.0),
    ];
    let tris: [[u32; 3]; 4] = [[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]];

    let mut buf = Vec::new();
    buf.extend_from_slice(VMAP_MAGIC);
    buf.extend_from_slice(b"WMOD");
    buf.extend_from_slice(&8u32.to_le_bytes());
    buf.extend_from_slice(&root_wmo_id.to_le_bytes());
    buf.extend_from_slice(b"GMOD");
    buf.extend_from_slice(&1u32.to_le_bytes());
    write_vec3(&mut buf, low);
    write_vec3(&mut buf, high);
    buf.extend_from_slice(&mogp_flags.to_le_bytes());
    buf.extend_from_slice(&group_wmo_id.to_le_bytes());

    buf.extend_from_slice(b"VERT");
    buf.extend_from_slice(&(4u32 + verts.len() as u32 * 12).to_le_bytes());
    buf.extend_from_slice(&(verts.len() as u32).to_le_bytes());
    for v in verts {
        write_vec3(&mut buf, v);
    }

    buf.extend_from_slice(b"TRIM");
    buf.extend_from_slice(&(4u32 + tris.len() as u32 * 12).to_le_bytes());
    buf.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for tri in tris {
        for idx in tri {
            buf.extend_from_slice(&idx.to_le_bytes());
        }
    }

    buf.extend_from_slice(b"MBIH");
    write_single_leaf_bih(&mut buf, low, high, &[0, 1, 2, 3]);

    buf.extend_from_slice(b"LIQU");
    if let Some((liq_type, level)) = liquid_level {
        let mut p = Vec::new();
        p.extend_from_slice(&0u32.to_le_bytes()); // tiles_x = 0 -> uniform height
        p.extend_from_slice(&0u32.to_le_bytes());
        write_vec3(&mut p, low);
        p.extend_from_slice(&liq_type.to_le_bytes());
        p.extend_from_slice(&level.to_le_bytes());
        buf.extend_from_slice(&(p.len() as u32).to_le_bytes());
        buf.extend_from_slice(&p);
    } else {
        buf.extend_from_slice(&0u32.to_le_bytes());
    }

    buf.extend_from_slice(b"GBIH");
    write_single_leaf_bih(&mut buf, low, high, &[0]);
    buf
}

fn build_dtree(entries: &[(u32, bool, &str, Vec3, Vec3)]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(VMAP_MAGIC);
    for &(display_id, is_wmo, name, low, high) in entries {
        buf.extend_from_slice(&display_id.to_le_bytes());
        buf.push(u8::from(is_wmo));
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name.as_bytes());
        write_vec3(&mut buf, low);
        write_vec3(&mut buf, high);
    }
    buf
}

fn constant_float_map_tile(height: f32) -> Vec<u8> {
    const V9: usize = 129 * 129;
    const V8: usize = 128 * 128;
    let mut b = Vec::new();
    b.extend_from_slice(b"MAPS");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&44u32.to_le_bytes());
    for _ in 0..5 {
        b.extend_from_slice(&0u32.to_le_bytes());
    }
    b.extend_from_slice(b"MHGT");
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&height.to_le_bytes());
    b.extend_from_slice(&height.to_le_bytes());
    for _ in 0..V9 {
        b.extend_from_slice(&height.to_le_bytes());
    }
    for _ in 0..V8 {
        b.extend_from_slice(&height.to_le_bytes());
    }
    b
}

fn world_player_at(map_id: u32, instance_id: u32, pos: Position) -> WorldObject {
    let mut obj = WorldObject::new(false, TypeId::Player, TypeMask::PLAYER | TypeMask::UNIT);
    obj.set_map(map_id, instance_id).expect("set_map");
    obj.relocate(pos);
    obj.object_mut().add_to_world();
    obj
}

#[test]
fn dynamic_go_door_los_floor_rotation_phase_and_instance_isolation_match_cpp() {
    let dir = TempDir::new("los-floor");
    let low = Vec3::new(-4.0, -4.0, 0.0);
    let high = Vec3::new(4.0, 4.0, 12.0);
    fs::write(
        dir.0.join("vmaps").join("test_door.vmo"),
        build_door_and_platform_vmo(700, 10, 0x0, None),
    )
    .expect("write door vmo");
    fs::write(
        dir.0.join("vmaps").join("GameObjectModels.dtree"),
        build_dtree(&[(5001, false, "test_door", low, high)]),
    )
    .expect("write dtree");
    // World (10, 20) sits in raw grid tile (31, 31) with flat ground Z = 2.0.
    fs::write(
        dir.0.join("maps").join("0000_31_31.map"),
        constant_float_map_tile(2.0),
    )
    .expect("write map tile");

    let vmap = Arc::new(StaticVMapManager::new(dir.0.join("vmaps"), true, true));
    let terrain = LiveTerrainHeights::new_with_static_vmap_line_of_sight(&dir.0, vmap.clone());

    let door_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 5001, 1);
    let mut door_phase = PhaseShift::default();
    door_phase.insert(42);
    let mut snap = DynamicGameObjectSnapshotLikeCpp {
        guid: door_guid,
        display_id: 5001,
        name_set_id: 0,
        position: Position::new(10.0, 20.0, 2.0, 0.0),
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: 1.0,
        spawned: true,
        collision_enabled: true,
        phase_shift: door_phase.clone(),
    };
    assert!(terrain.sync_dynamic_gameobject_like_cpp(0, 1, &snap));

    let mut p_left = world_player_at(0, 1, Position::new(5.0, 20.0, 4.0, 0.0));
    let mut p_right = world_player_at(0, 1, Position::new(15.0, 20.0, 4.0, 0.0));
    p_left.phase_shift_mut().insert(42);
    p_right.phase_shift_mut().insert(42);

    // 1. Closed door blocks default LINEOFSIGHT_ALL_CHECKS LoS in matching phase & instance 1.
    assert!(!terrain.is_within_los_like_cpp(0, &p_left, &p_right));
    // Static-only option ignores dynamic GO collision.
    assert!(terrain.is_within_los_with_options_like_cpp(
        0,
        &p_left,
        &p_right,
        LineOfSightOptions::STATIC_ONLY,
    ));
    // CheckGameObjectLoS = false disables dynamic GO LoS globally on the manager.
    let no_go_los = Arc::new(
        StaticVMapManager::new(dir.0.join("vmaps"), true, true).with_check_gobject_los(false),
    );
    let terrain_no_go_los =
        LiveTerrainHeights::new_with_static_vmap_line_of_sight(&dir.0, no_go_los);
    assert!(terrain_no_go_los.sync_dynamic_gameobject_like_cpp(0, 1, &snap));
    assert!(terrain_no_go_los.is_within_los_like_cpp(0, &p_left, &p_right));

    // 2. Different instance (instance 2) is completely unaffected by instance 1's door.
    let mut p_inst2_a = world_player_at(0, 2, Position::new(5.0, 20.0, 4.0, 0.0));
    let mut p_inst2_b = world_player_at(0, 2, Position::new(15.0, 20.0, 4.0, 0.0));
    p_inst2_a.phase_shift_mut().insert(42);
    p_inst2_b.phase_shift_mut().insert(42);
    assert!(terrain.is_within_los_like_cpp(0, &p_inst2_a, &p_inst2_b));

    // 3. Different phase sees clear LoS through the phased door.
    let mut p_other_a = world_player_at(0, 1, Position::new(5.0, 20.0, 4.0, 0.0));
    let mut p_other_b = world_player_at(0, 1, Position::new(15.0, 20.0, 4.0, 0.0));
    p_other_a.phase_shift_mut().insert(99);
    p_other_b.phase_shift_mut().insert(99);
    assert!(terrain.is_within_los_like_cpp(0, &p_other_a, &p_other_b));

    // 4. getObjectHitPos hits x = 10.0 and pulls back by modify_dist = -0.5 -> x = 9.5.
    let (hit, hit_pos) = terrain.dynamic_object_hit_pos_like_cpp(
        0,
        1,
        Position::new(5.0, 20.0, 5.0, 0.0),
        Position::new(15.0, 20.0, 5.0, 0.0),
        -0.5,
        &door_phase,
    );
    assert!(hit);
    assert!((hit_pos.x - 9.5).abs() < 1e-3, "got hit_pos={hit_pos:?}");

    // 5. GameObject floor height: deck is at local z = 8.0 + pos.z 2.0 = 10.0 > static ground 2.0.
    let go_floor = terrain.gameobject_floor_like_cpp(0, 1, 11.0, 20.0, 15.0, 50.0, &door_phase);
    assert!(
        (go_floor - 10.0).abs() < 1e-3,
        "expected go_floor 10.0, got {go_floor}"
    );
    let combined = terrain.map_height_like_cpp(0, 1, 11.0, 20.0, 15.0, true, 50.0, &door_phase);
    assert!(
        (combined - 10.0).abs() < 1e-3,
        "expected combined Map::GetHeight 10.0, got {combined}"
    );
    // Through GridMapTerrain MapWorldObjectEnvironment seam (`floor_z` & `map_height`):
    let grid_terrain = GridMapTerrain::new(0, &dir.0).with_static_vmap_line_of_sight(vmap);
    let mut walker = world_player_at(0, 1, Position::new(11.0, 20.0, 15.0, 0.0));
    walker.phase_shift_mut().insert(42);
    assert!(
        (grid_terrain.floor_z(&walker, Position::new(11.0, 20.0, 15.0, 0.0), 50.0) - 10.0).abs()
            < 1e-3
    );
    assert!(
        (grid_terrain.map_height(&walker, 11.0, 20.0, 15.0, WorldObjectHeightQuery::default())
            - 10.0)
            .abs()
            < 1e-3
    );

    // 6. Rotate door 90 deg around Z with scale = 2.0: wall now lies along y = 20, deck at z = 2 + 16 = 18.
    let half = std::f32::consts::FRAC_PI_4;
    snap.rotation = [0.0, 0.0, half.sin(), half.cos()];
    snap.scale = 2.0;
    assert!(terrain.sync_dynamic_gameobject_like_cpp(0, 1, &snap));
    // Old X-crossing ray at y = 25 is now parallel to the rotated wall -> CLEAR.
    p_left.relocate(Position::new(5.0, 25.0, 10.0, 0.0));
    p_right.relocate(Position::new(15.0, 25.0, 10.0, 0.0));
    assert!(terrain.is_within_los_like_cpp(0, &p_left, &p_right));
    // Y-crossing ray through y = 20 at x = 10, z = 10 -> BLOCKED.
    p_left.relocate(Position::new(10.0, 15.0, 10.0, 0.0));
    p_right.relocate(Position::new(10.0, 25.0, 10.0, 0.0));
    assert!(!terrain.is_within_los_like_cpp(0, &p_left, &p_right));
    // Scaled deck floor is 2.0 + 8.0 * 2.0 = 18.0.
    let scaled_floor = terrain.gameobject_floor_like_cpp(0, 1, 10.0, 20.0, 25.0, 50.0, &door_phase);
    assert!(
        (scaled_floor - 18.0).abs() < 1e-3,
        "expected scaled deck height 18.0, got {scaled_floor}"
    );

    // 7. Disabling collision (opening door) immediately clears LoS and drops floor back to ground 2.0.
    snap.collision_enabled = false;
    assert!(terrain.sync_dynamic_gameobject_like_cpp(0, 1, &snap));
    assert!(terrain.is_within_los_like_cpp(0, &p_left, &p_right));
    assert_eq!(
        terrain.gameobject_floor_like_cpp(0, 1, 10.0, 20.0, 25.0, 50.0, &door_phase),
        VMAP_INVALID_HEIGHT_VALUE
    );
    let fallback_ground =
        terrain.map_height_like_cpp(0, 1, 10.0, 20.0, 25.0, true, 50.0, &door_phase);
    assert!(
        (fallback_ground - 2.0).abs() < 1e-2,
        "expected fallback ground 2.0, got {fallback_ground}"
    );
}

#[test]
fn dynamic_wmo_platform_merges_area_outdoors_and_liquid_in_full_terrain_status() {
    let dir = TempDir::new("wmo-status");
    let low = Vec3::new(-4.0, -4.0, 0.0);
    let high = Vec3::new(4.0, 4.0, 12.0);
    // Dynamic WMO (`is_wmo = true`), interior MOGP flag `0x2000` (indoors), uniform water at local z = 10.0.
    fs::write(
        dir.0.join("vmaps").join("lk_platform.vmo"),
        build_door_and_platform_vmo(888, 12, 0x2000, Some((1, 10.0))),
    )
    .expect("write wmo vmo");
    fs::write(
        dir.0.join("vmaps").join("GameObjectModels.dtree"),
        build_dtree(&[(6001, true, "lk_platform", low, high)]),
    )
    .expect("write dtree");
    fs::write(
        dir.0.join("maps").join("0000_31_31.map"),
        constant_float_map_tile(1.0),
    )
    .expect("write map tile");

    let wmo_lookup = Arc::new(WmoAreaTableLookupLikeCpp::from_entries([
        WmoAreaTableEntry {
            id: 1,
            area_name: "Icecrown Citadel".to_owned(),
            wmo_id: 888,
            name_set_id: 3,
            wmo_group_id: 12,
            sound_provider_pref: 0,
            sound_provider_pref_underwater: 0,
            ambience_id: 0,
            uw_ambience: 0,
            zone_music: 0,
            uw_zone_music: 0,
            intro_sound: 0,
            uw_intro_sound: 0,
            area_table_id: 4812,
            flags: 0x02, // force indoors
        },
    ]));
    let area_table = AreaTableStore::from_entries([AreaTableEntry {
        id: 4812,
        continent_id: 0,
        parent_area_id: 0,
        area_bit: -1,
        exploration_level: 80,
        mount_flags: 0,
        flags: 0,
    }]);
    let liquid_store = LiquidTypeStore::from_entries([LiquidTypeEntry {
        id: 1,
        name: "Water".to_owned(),
        texture: std::array::from_fn(|_| String::new()),
        flags: 0,
        sound_bank: 0,
        sound_id: 0,
        spell_id: 0,
        max_darken_depth: 0.0,
        fog_darken_intensity: 0.0,
        amb_darken_intensity: 0.0,
        dir_darken_intensity: 0.0,
        light_id: 0,
        particle_scale: 0.0,
        particle_movement: 0,
        particle_tex_slots: 0,
        material_id: 0,
        minimap_static_col: 0,
        frame_count_texture: [0; 6],
        color: [0; 2],
        float_values: [0.0; 18],
        int_values: [0; 4],
        coefficient: [0.0; 4],
    }]);

    let vmap = Arc::new(StaticVMapManager::new(dir.0.join("vmaps"), true, true));
    let terrain = LiveTerrainHeights::new_with_static_vmap_line_of_sight(&dir.0, vmap)
        .with_wmo_area_table_like_cpp(wmo_lookup);

    let platform_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 6001, 1);
    let snap = DynamicGameObjectSnapshotLikeCpp {
        guid: platform_guid,
        display_id: 6001,
        name_set_id: 3,
        position: Position::new(10.0, 20.0, 5.0, 0.0),
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: 1.0,
        spawned: true,
        collision_enabled: true,
        phase_shift: PhaseShift::default(),
    };
    assert!(terrain.sync_dynamic_gameobject_like_cpp(0, 5, &snap));

    // Deck world Z = 5.0 + 8.0 = 13.0; liquid world Z = 5.0 + 10.0 = 15.0; probe at z = 14.0 -> IN_WATER.
    let status = terrain.full_terrain_status_for_phase_like_cpp(
        0,
        5,
        &PhaseShift::default(),
        11.0,
        20.0,
        14.0,
        LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 0,
    );
    assert!((status.floor_z - 13.0).abs() < 1e-3, "got {status:?}");
    assert_eq!(status.area_id, 4812);
    assert!(!status.outdoors);
    assert_eq!(status.liquid_status, Z_LIQUID_STATUS_IN_WATER_LIKE_CPP);
    assert!((status.liquid_data.expect("liquid").level - 15.0).abs() < 1e-3);

    // Removing the dynamic WMO reverts to flat ground Z = 1.0, outdoors, no water.
    assert!(terrain.remove_dynamic_gameobject_like_cpp(0, 5, platform_guid));
    let reverted = terrain.full_terrain_status_for_phase_like_cpp(
        0,
        5,
        &PhaseShift::default(),
        11.0,
        20.0,
        14.0,
        LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
        2.031_28,
        Some(&area_table),
        Some(&liquid_store),
        |_| 12,
    );
    assert!((reverted.floor_z - 1.0).abs() < 1e-2);
    assert_eq!(reverted.area_id, 12);
    assert!(reverted.outdoors);
    assert_eq!(reverted.liquid_status, Z_LIQUID_STATUS_NO_WATER_LIKE_CPP);
}

#[test]
fn canonical_map_gameobject_sync_tracks_door_state_despawn_and_bvh_balance() {
    let dir = TempDir::new("canonical-sync");
    let low = Vec3::new(-4.0, -4.0, 0.0);
    let high = Vec3::new(4.0, 4.0, 12.0);
    fs::write(
        dir.0.join("vmaps").join("gate_door.vmo"),
        build_door_and_platform_vmo(701, 1, 0x0, None),
    )
    .expect("write gate vmo");
    fs::write(
        dir.0.join("vmaps").join("GameObjectModels.dtree"),
        build_dtree(&[(5501, false, "gate_door", low, high)]),
    )
    .expect("write dtree");

    let vmap = Arc::new(StaticVMapManager::new(dir.0.join("vmaps"), true, true));
    let terrain = LiveTerrainHeights::new_with_static_vmap_line_of_sight(&dir.0, vmap);

    let manager = shared_map_manager();
    let door_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 5501, 100);
    let make_door = |guid: ObjectGuid, spawn_id: u64, pos: Position| -> GameObject {
        let mut go = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
            guid,
            spawn_id,
            map_id: 0,
            instance_id: 0,
            position: pos,
            rotation: [0.0, 0.0, 0.0, 1.0],
            anim_progress: 100,
            go_state: GoState::Ready,
            art_kit: 0,
            dynamic: false,
            template: GameObjectTemplateLifecycleRecord {
                entry: 5501,
                name: "Gate Door".to_owned(),
                go_type: u32::from(GAMEOBJECT_TYPE_DOOR),
                display_id: 5501,
                scale: 1.0,
                faction: 0,
                flags: 0,
                level: 0,
                percent_health: 100,
                custom_param: 0,
                world_effect_id: 0,
                anim_kit_id: 0,
                data: [0; MAX_GAMEOBJECT_DATA],
            },
        })
        .expect("create door");
        go.set_loot_state(LootState::Ready, None);
        go.set_spawned_by_default(true);
        go
    };
    {
        let mut guard = manager.lock().expect("map manager lock");
        let managed = guard.create_world_map(0, 0);
        let pos = Position::new(10.0, 20.0, 0.0, 0.0);
        let cell = wow_map::cell_from_world(pos.x, pos.y);
        managed.map_mut().ensure_grid_loaded(&cell);
        let go = make_door(door_guid, 100, pos);
        managed
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();

        // Add 5 extra doors far away so unbalanced_times reaches >= 5 and triggers BVH balance.
        for extra in 1..=5_u64 {
            let extra_guid = ObjectGuid::create_world_object(
                HighGuid::GameObject,
                0,
                1,
                0,
                0,
                5501,
                (100 + extra) as i64,
            );
            let epos = Position::new(100.0 + extra as f32 * 20.0, 20.0, 0.0, 0.0);
            let ecell = wow_map::cell_from_world(epos.x, epos.y);
            managed.map_mut().ensure_grid_loaded(&ecell);
            let ego = make_door(extra_guid, 100 + extra, epos);
            managed
                .map_mut()
                .add_map_object_record_to_map_like_cpp(
                    MapObjectRecord::new_game_object(ego).unwrap(),
                )
                .unwrap();
        }
    }

    // Tick with CHECK_TREE_PERIOD_MS_LIKE_CPP (200ms) -> syncs all 6 doors and builds BVH.
    let s1 = sync_canonical_gameobjects_to_dynamic_tree_like_cpp(
        &manager,
        &terrain,
        CHECK_TREE_PERIOD_MS_LIKE_CPP,
    );
    assert_eq!(s1.maps_ticked, 1);
    assert_eq!(s1.synced_models, 6);
    assert_eq!(s1.pruned_models, 0);

    let p_a = world_player_at(0, 0, Position::new(5.0, 20.0, 2.0, 0.0));
    let p_b = world_player_at(0, 0, Position::new(15.0, 20.0, 2.0, 0.0));
    // Closed door blocks LoS even after BVH balance.
    assert!(!terrain.is_within_los_like_cpp(0, &p_a, &p_b));

    // Open door (`UseDoorOrButton` -> `GoState::Active`) and re-sync.
    {
        let mut guard = manager.lock().expect("map manager lock");
        let managed = guard.find_map_mut(0, 0).expect("map 0");
        let go = managed
            .map_mut()
            .get_typed_game_object_mut(door_guid)
            .expect("door");
        go.use_door_or_button_like_cpp(10, false, None, 1_000);
        assert_eq!(go.data().state, GoState::Active as i8);
    }
    let _ = sync_canonical_gameobjects_to_dynamic_tree_like_cpp(&manager, &terrain, 50);
    assert!(terrain.is_within_los_like_cpp(0, &p_a, &p_b));

    // Close door (`ResetDoorOrButton` -> `GoState::Ready`) and re-sync -> blocked again.
    {
        let mut guard = manager.lock().expect("map manager lock");
        let managed = guard.find_map_mut(0, 0).expect("map 0");
        let go = managed
            .map_mut()
            .get_typed_game_object_mut(door_guid)
            .expect("door");
        assert!(go.reset_door_or_button_like_cpp());
        assert_eq!(go.data().state, GoState::Ready as i8);
    }
    let _ = sync_canonical_gameobjects_to_dynamic_tree_like_cpp(&manager, &terrain, 50);
    assert!(!terrain.is_within_los_like_cpp(0, &p_a, &p_b));

    // Remove door from canonical map -> next sync prunes it and clears LoS.
    {
        let mut guard = manager.lock().expect("map manager lock");
        let managed = guard.find_map_mut(0, 0).expect("map 0");
        managed.map_mut().remove_map_object(door_guid);
    }
    let s4 = sync_canonical_gameobjects_to_dynamic_tree_like_cpp(&manager, &terrain, 50);
    assert_eq!(s4.pruned_models, 1);
    assert!(terrain.is_within_los_like_cpp(0, &p_a, &p_b));
}
