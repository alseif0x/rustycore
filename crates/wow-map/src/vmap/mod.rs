//! Static VMap binary parser (`VMAP_4.B`), BIH ray/point traversal, and
//! line-of-sight / height manager.
//!
//! C++ anchors:
//! - `Map::isInLineOfSight` (`server/game/Maps/Map.cpp`) checks static VMAP
//!   first and rejects immediately when it is blocked.
//! - `VMapManager2` (`common/Collision/Management/VMapManager2.cpp`) converts
//!   world coordinates to VMAP internal representation and manages `.vmtree` /
//!   `.vmtile` / `.vmo` loading, LOS, height, and hit-position queries.
//! - `StaticMapTree` (`common/Collision/Maps/MapTree.cpp`), `WorldModel` /
//!   `GroupModel` (`common/Collision/Models/WorldModel.cpp`), `ModelInstance`
//!   (`common/Collision/Models/ModelInstance.cpp`), and `BIH`
//!   (`common/Collision/BoundingIntervalHierarchy.{h,cpp}`).

mod bih;
mod dynamic_tree;
mod location;
mod manager;
mod math;
mod model;

use std::collections::HashSet;
use std::fmt;

use wow_core::{ObjectGuid, Position};
use wow_entities::PhaseShift;

pub use bih::Bih;
pub use dynamic_tree::{
    CHECK_TREE_PERIOD_MS_LIKE_CPP, DynamicGameObjectSnapshotLikeCpp, DynamicMapTree,
    GameObjectModel, GameObjectModelData, GameObjectModelList,
};
pub use location::{
    LIQUID_TILE_SIZE, LocationInfo, VMapAreaAndLiquidData, VMapAreaInfo, VMapLiquidInfo,
};
pub use manager::{
    StaticMapTree, StaticVMapManager, VMAP_DISABLE_AREAFLAG, VMAP_DISABLE_HEIGHT,
    VMAP_DISABLE_LIQUIDSTATUS, VMAP_DISABLE_LOS,
};
pub use math::{AaBox, Mat3, Ray, Vec3, intersect_triangle};
pub use model::{
    GroupModel, MOD_HAS_BOUND, MOD_M2, MOD_PARENT_SPAWN, MeshTriangle, ModelIgnoreFlags,
    ModelInstance, ModelSpawn, VMAP_MAGIC, WmoLiquid, WorldModel,
};

/// C++ `VMapManager2::convertPositionToInternalRep`: half of the 64x64 grid map.
const VMAP_INTERNAL_MID: f32 = 0.5 * 64.0 * 533.333_333_33;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VMapPosition {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl VMapPosition {
    #[must_use]
    pub const fn from_world(position: Position) -> Self {
        Self {
            x: position.x,
            y: position.y,
            z: position.z,
        }
    }

    #[must_use]
    pub fn to_internal_rep_like_cpp(self) -> Self {
        Self {
            x: VMAP_INTERNAL_MID - self.x,
            y: VMAP_INTERNAL_MID - self.y,
            z: self.z,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VMapLineOfSightEndpoint {
    pub world: VMapPosition,
    pub internal: VMapPosition,
}

impl VMapLineOfSightEndpoint {
    #[must_use]
    pub fn from_world(position: Position) -> Self {
        let world = VMapPosition::from_world(position);
        Self {
            world,
            internal: world.to_internal_rep_like_cpp(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VMapLineOfSightQuery {
    pub map_id: u32,
    pub from: VMapLineOfSightEndpoint,
    pub to: VMapLineOfSightEndpoint,
}

impl VMapLineOfSightQuery {
    #[must_use]
    pub fn from_world(map_id: u32, from: Position, to: Position) -> Self {
        Self {
            map_id,
            from: VMapLineOfSightEndpoint::from_world(from),
            to: VMapLineOfSightEndpoint::from_world(to),
        }
    }

    #[must_use]
    pub fn same_internal_position_like_cpp(&self) -> bool {
        self.from.internal == self.to.internal
    }
}

/// Static VMAP LOS and height provider (`VMapManager2` seam).
pub trait StaticVMapLineOfSightProvider: fmt::Debug + Send + Sync {
    fn is_in_line_of_sight(&self, query: VMapLineOfSightQuery) -> bool;

    /// C++ `VMapManager2::getHeight`: static model surface height under `(x, y, z)`
    /// within `max_search_dist`, or `VMAP_INVALID_HEIGHT_VALUE` if none / disabled.
    fn get_height(&self, _map_id: u32, _x: f32, _y: f32, _z: f32, _max_search_dist: f32) -> f32 {
        crate::terrain::VMAP_INVALID_HEIGHT_VALUE
    }

    /// Eagerly load the static VMap tile corresponding to raw grid `(gx, gy)`
    /// (`TerrainInfo::LoadVMap`).
    fn load_tile(&self, _map_id: u32, _gx: i32, _gy: i32) {}

    /// C++ `VMapManager2::getAreaAndLiquidData`: static WMO area/floor/liquid query
    /// in world coordinates. Returns `VMapAreaAndLiquidData::default()` when absent/disabled.
    fn get_area_and_liquid_data(
        &self,
        _map_id: u32,
        _x: f32,
        _y: f32,
        _z: f32,
    ) -> VMapAreaAndLiquidData {
        VMapAreaAndLiquidData::default()
    }

    /// C++ `DynamicMapTree::isInLineOfSight` (`Map.cpp:1754-1756`).
    fn is_in_dynamic_line_of_sight(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _from: Position,
        _to: Position,
        _phase_shift: &PhaseShift,
    ) -> bool {
        true
    }

    /// C++ `Map::GetGameObjectFloor` / `DynamicMapTree::getHeight` (`Map.h:461-464`).
    fn get_dynamic_height(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _x: f32,
        _y: f32,
        _z: f32,
        _max_search_dist: f32,
        _phase_shift: &PhaseShift,
    ) -> f32 {
        crate::terrain::VMAP_INVALID_HEIGHT_VALUE
    }

    /// C++ `DynamicMapTree::getAreaAndLiquidData` (`TerrainMgr.cpp:337, 360-368`).
    fn get_dynamic_area_and_liquid_data(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _x: f32,
        _y: f32,
        _z: f32,
        _phase_shift: &PhaseShift,
    ) -> VMapAreaAndLiquidData {
        VMapAreaAndLiquidData::default()
    }

    /// C++ `Map::getObjectHitPos` / `DynamicMapTree::getObjectHitPos` (`Map.cpp:1760-1772`).
    fn get_dynamic_object_hit_pos(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _from: Position,
        to: Position,
        _modify_dist: f32,
        _phase_shift: &PhaseShift,
    ) -> (bool, Position) {
        (false, to)
    }

    /// Insert or update one canonical `GameObject` in the `(map_id, instance_id)` dynamic tree.
    fn sync_dynamic_gameobject(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _snapshot: &DynamicGameObjectSnapshotLikeCpp,
    ) -> bool {
        false
    }

    /// Remove one `GameObject` from the `(map_id, instance_id)` dynamic tree.
    fn remove_dynamic_gameobject(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _guid: ObjectGuid,
    ) -> bool {
        false
    }

    /// Remove any stale dynamic tree entries not present in `live_guids`.
    fn retain_dynamic_gameobjects(
        &self,
        _map_id: u32,
        _instance_id: u32,
        _live_guids: &HashSet<ObjectGuid>,
    ) -> usize {
        0
    }

    /// Advance the `200ms` dynamic tree balance timer (`Map::Update -> _dynamicTree.update(t_diff)`).
    fn update_dynamic_tree(&self, _map_id: u32, _instance_id: u32, _diff_ms: u32) {}

    /// Force an immediate BVH balance on the `(map_id, instance_id)` dynamic tree.
    fn balance_dynamic_tree(&self, _map_id: u32, _instance_id: u32) {}
}

pub type SharedStaticVMapLineOfSightProvider = std::sync::Arc<dyn StaticVMapLineOfSightProvider>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempVMapDir(PathBuf);

    impl TempVMapDir {
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "rustycore-vmap-test-{}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp vmap dir");
            Self(dir)
        }
    }

    impl Drop for TempVMapDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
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
        let tree = [3u32 << 30, objects.len() as u32, 0u32];
        buf.extend_from_slice(&(tree.len() as u32).to_le_bytes());
        for word in tree {
            buf.extend_from_slice(&word.to_le_bytes());
        }
        buf.extend_from_slice(&(objects.len() as u32).to_le_bytes());
        for &obj in objects {
            buf.extend_from_slice(&obj.to_le_bytes());
        }
    }

    /// Build a synthetic `.vmo` containing a 2-triangle quad wall in object space
    /// at `x = 0`, spanning `y in [-5, 5]`, `z in [0, 10]`, plus a flat roof at `z = 10`
    /// spanning `x in [-5, 5], y in [-5, 5]`.
    fn build_synthetic_wall_and_roof_vmo() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(VMAP_MAGIC);
        buf.extend_from_slice(b"WMOD");
        buf.extend_from_slice(&8u32.to_le_bytes()); // chunkSize
        buf.extend_from_slice(&42u32.to_le_bytes()); // RootWMOID

        buf.extend_from_slice(b"GMOD");
        buf.extend_from_slice(&1u32.to_le_bytes()); // 1 GroupModel

        let low = Vec3::new(-5.0, -5.0, 0.0);
        let high = Vec3::new(5.0, 5.0, 10.0);
        write_vec3(&mut buf, low);
        write_vec3(&mut buf, high);
        buf.extend_from_slice(&0x2000u32.to_le_bytes()); // mogpFlags
        buf.extend_from_slice(&7u32.to_le_bytes()); // groupWMOID

        let verts = [
            // Wall at x = 0: y in [-5, 5], z in [0, 10]
            Vec3::new(0.0, -5.0, 0.0),
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(0.0, 5.0, 10.0),
            Vec3::new(0.0, -5.0, 10.0),
            // Roof at z = 10: x in [-5, 5], y in [-5, 5]
            Vec3::new(-5.0, -5.0, 10.0),
            Vec3::new(5.0, -5.0, 10.0),
            Vec3::new(5.0, 5.0, 10.0),
            Vec3::new(-5.0, 5.0, 10.0),
        ];
        buf.extend_from_slice(b"VERT");
        let vert_chunk_size = 4u32 + (verts.len() as u32) * 12;
        buf.extend_from_slice(&vert_chunk_size.to_le_bytes());
        buf.extend_from_slice(&(verts.len() as u32).to_le_bytes());
        for v in verts {
            write_vec3(&mut buf, v);
        }

        let tris = [
            [0u32, 1, 2],
            [0, 2, 3],
            [4, 5, 6],
            [4, 6, 7],
        ];
        buf.extend_from_slice(b"TRIM");
        let tri_chunk_size = 4u32 + (tris.len() as u32) * 12;
        buf.extend_from_slice(&tri_chunk_size.to_le_bytes());
        buf.extend_from_slice(&(tris.len() as u32).to_le_bytes());
        for t in tris {
            for idx in t {
                buf.extend_from_slice(&idx.to_le_bytes());
            }
        }

        buf.extend_from_slice(b"MBIH");
        write_single_leaf_bih(&mut buf, low, high, &[0, 1, 2, 3]);

        buf.extend_from_slice(b"LIQU");
        buf.extend_from_slice(&0u32.to_le_bytes()); // no liquid

        buf.extend_from_slice(b"GBIH");
        write_single_leaf_bih(&mut buf, low, high, &[0]);

        buf
    }

    fn build_synthetic_vmtree(spawn_id: u32, bound_low: Vec3, bound_high: Vec3) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(VMAP_MAGIC);
        buf.extend_from_slice(b"NODE");
        write_single_leaf_bih(&mut buf, bound_low, bound_high, &[0]);
        buf.extend_from_slice(b"SIDX");
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&spawn_id.to_le_bytes());
        buf
    }

    fn build_synthetic_vmtile(
        spawn_id: u32,
        pos: Vec3,
        rot_deg: Vec3,
        scale: f32,
        bound_low: Vec3,
        bound_high: Vec3,
        model_name: &str,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(VMAP_MAGIC);
        buf.extend_from_slice(&1u32.to_le_bytes()); // 1 spawn
        buf.push(MOD_HAS_BOUND); // flags
        buf.push(0); // adtId
        buf.extend_from_slice(&spawn_id.to_le_bytes());
        write_vec3(&mut buf, pos);
        write_vec3(&mut buf, rot_deg);
        buf.extend_from_slice(&scale.to_le_bytes());
        write_vec3(&mut buf, bound_low);
        write_vec3(&mut buf, bound_high);
        buf.extend_from_slice(&(model_name.len() as u32).to_le_bytes());
        buf.extend_from_slice(model_name.as_bytes());
        buf
    }

    #[test]
    fn vmap_los_query_converts_world_coordinates_to_internal_rep_like_cpp() {
        let query = VMapLineOfSightQuery::from_world(
            0,
            Position::new(100.0, -200.0, 30.0, 1.0),
            Position::new(-50.0, 25.0, 40.0, 2.0),
        );

        assert_eq!(query.map_id, 0);
        assert_eq!(
            query.from.world,
            VMapPosition {
                x: 100.0,
                y: -200.0,
                z: 30.0
            }
        );
        assert!((query.from.internal.x - (VMAP_INTERNAL_MID - 100.0)).abs() < f32::EPSILON);
        assert!((query.from.internal.y - (VMAP_INTERNAL_MID + 200.0)).abs() < f32::EPSILON);
        assert_eq!(query.from.internal.z, 30.0);
        assert!((query.to.internal.x - (VMAP_INTERNAL_MID + 50.0)).abs() < f32::EPSILON);
        assert!((query.to.internal.y - (VMAP_INTERNAL_MID - 25.0)).abs() < f32::EPSILON);
        assert_eq!(query.to.internal.z, 40.0);
    }

    #[test]
    fn same_internal_position_matches_cpp_vmap_manager_short_circuit() {
        let query = VMapLineOfSightQuery::from_world(
            1,
            Position::new(1.0, 2.0, 3.0, 0.0),
            Position::new(1.0, 2.0, 3.0, 5.0),
        );

        assert!(query.same_internal_position_like_cpp());
    }

    #[test]
    fn static_vmap_manager_parses_vmtree_vmtile_vmo_and_evaluates_los_and_height() {
        let dir = TempVMapDir::new();
        // Place wall at world (10, 20, 0) => internal (mid - 10, mid - 20, 0)
        // Raw grid tile for (10, 20): gx = 31, gy = 31 => 0000_31_31.vmtile
        let wall_world = VMapPosition {
            x: 10.0,
            y: 20.0,
            z: 0.0,
        };
        let wall_internal = wall_world.to_internal_rep_like_cpp();
        let center = Vec3::new(wall_internal.x, wall_internal.y, wall_internal.z);
        let bound_low = Vec3::new(center.x - 5.0, center.y - 5.0, 0.0);
        let bound_high = Vec3::new(center.x + 5.0, center.y + 5.0, 10.0);

        std::fs::write(
            dir.0.join("test_wall.vmo"),
            build_synthetic_wall_and_roof_vmo(),
        )
        .expect("write vmo");
        std::fs::write(
            dir.0.join("0000.vmtree"),
            build_synthetic_vmtree(99, bound_low, bound_high),
        )
        .expect("write vmtree");
        std::fs::write(
            dir.0.join("0000_31_31.vmtile"),
            build_synthetic_vmtile(
                99,
                center,
                Vec3::ZERO,
                1.0,
                bound_low,
                bound_high,
                "test_wall",
            ),
        )
        .expect("write vmtile");

        let mgr = StaticVMapManager::new(&dir.0, true, true);

        // Ray straight through the wall at x = 10, y = 20, z = 5 -> BLOCKED
        let blocked = VMapLineOfSightQuery::from_world(
            0,
            Position::new(5.0, 20.0, 5.0, 0.0),
            Position::new(15.0, 20.0, 5.0, 0.0),
        );
        assert!(!mgr.is_in_line_of_sight(blocked));

        // Ray over the wall at z = 12 -> CLEAR
        let over_wall = VMapLineOfSightQuery::from_world(
            0,
            Position::new(5.0, 20.0, 12.0, 0.0),
            Position::new(15.0, 20.0, 12.0, 0.0),
        );
        assert!(mgr.is_in_line_of_sight(over_wall));

        // Ray completely beside the wall at y = 30 -> CLEAR
        let beside_wall = VMapLineOfSightQuery::from_world(
            0,
            Position::new(5.0, 30.0, 5.0, 0.0),
            Position::new(15.0, 30.0, 5.0, 0.0),
        );
        assert!(mgr.is_in_line_of_sight(beside_wall));

        // Height query from above the roof (z = 15) hits roof at z = 10.0
        let roof_z = mgr.get_height(0, 11.0, 20.0, 15.0, 50.0);
        assert!(
            (roof_z - 10.0).abs() < 1e-3,
            "expected roof height 10.0, got {roof_z}"
        );

        // Height query away from model returns VMAP_INVALID_HEIGHT_VALUE
        assert_eq!(
            mgr.get_height(0, 100.0, 100.0, 15.0, 50.0),
            crate::terrain::VMAP_INVALID_HEIGHT_VALUE
        );

        // DisableMgr VMAP_DISABLE_LOS bypasses LOS check
        let disabled_los = StaticVMapManager::new(&dir.0, true, true)
            .with_disable_checker(|map_id, flags| map_id == 0 && (flags & VMAP_DISABLE_LOS) != 0);
        assert!(disabled_los.is_in_line_of_sight(blocked));
        assert!((disabled_los.get_height(0, 11.0, 20.0, 15.0, 50.0) - 10.0).abs() < 1e-3);

        // Config disable switches
        let cfg_off = StaticVMapManager::new(&dir.0, false, false);
        assert!(cfg_off.is_in_line_of_sight(blocked));
        assert_eq!(
            cfg_off.get_height(0, 11.0, 20.0, 15.0, 50.0),
            crate::terrain::VMAP_INVALID_HEIGHT_VALUE
        );
    }

    #[test]
    fn static_vmap_manager_handles_rotated_and_scaled_model_instance() {
        let dir = TempVMapDir::new();
        // Wall originally lies on x = 0 (y in [-5, 5]). Rotating 90 deg around Z
        // (`rot.y = 90.0`) turns it into a wall on y = 0 (x in [-10, 10] with scale 2.0).
        let center_world = VMapPosition {
            x: 10.0,
            y: 20.0,
            z: 0.0,
        };
        let center_int = center_world.to_internal_rep_like_cpp();
        let center = Vec3::new(center_int.x, center_int.y, center_int.z);
        let bound_low = Vec3::new(center.x - 10.0, center.y - 10.0, 0.0);
        let bound_high = Vec3::new(center.x + 10.0, center.y + 10.0, 20.0);

        std::fs::write(
            dir.0.join("rot_wall.vmo"),
            build_synthetic_wall_and_roof_vmo(),
        )
        .expect("write vmo");
        std::fs::write(
            dir.0.join("0000.vmtree"),
            build_synthetic_vmtree(100, bound_low, bound_high),
        )
        .expect("write vmtree");
        std::fs::write(
            dir.0.join("0000_31_31.vmtile"),
            build_synthetic_vmtile(
                100,
                center,
                Vec3::new(0.0, 90.0, 0.0),
                2.0,
                bound_low,
                bound_high,
                "rot_wall",
            ),
        )
        .expect("write vmtile");

        let mgr = StaticVMapManager::new(&dir.0, true, true);

        // Ray crossing y = 20 at x = 10, z = 15 (within scaled height 20) -> BLOCKED
        assert!(!mgr.is_in_line_of_sight(VMapLineOfSightQuery::from_world(
            0,
            Position::new(10.0, 15.0, 15.0, 0.0),
            Position::new(10.0, 25.0, 15.0, 0.0),
        )));

        // Ray parallel to the rotated wall (crossing x = 10 at y = 25, z = 15) -> CLEAR
        assert!(mgr.is_in_line_of_sight(VMapLineOfSightQuery::from_world(
            0,
            Position::new(2.0, 25.0, 15.0, 0.0),
            Position::new(18.0, 25.0, 15.0, 0.0),
        )));

        // Scaled roof height is 10.0 * 2.0 = 20.0
        let roof_z = mgr.get_height(0, 10.0, 20.0, 25.0, 50.0);
        assert!(
            (roof_z - 20.0).abs() < 1e-3,
            "expected scaled roof height 20.0, got {roof_z}"
        );
    }

    #[test]
    fn real_extracted_northshire_vmaps_parse_and_block_through_abbey_wall_when_present() {
        let real_vmaps = PathBuf::from("/home/server/woltk-server-core/Data/vmaps");
        if !real_vmaps.join("0000.vmtree").exists() || !real_vmaps.join("0000_32_48.vmtile").exists()
        {
            return;
        }

        let mgr = StaticVMapManager::new(&real_vmaps, true, true);

        // Northshire Abbey spawn plaza (open courtyard): (-8949.95, -132.49, 83.53) to (-8940.0, -132.49, 83.53)
        // Clear LOS outdoors in front of the abbey steps.
        let open_courtyard = VMapLineOfSightQuery::from_world(
            0,
            Position::new(-8949.95, -132.49, 85.0, 0.0),
            Position::new(-8940.0, -132.49, 85.0, 0.0),
        );
        assert!(
            mgr.is_in_line_of_sight(open_courtyard),
            "open courtyard in Northshire should have clear LOS"
        );

        // Straight vertical height probe above Northshire Abbey WMO center
        // (`FILE0001A242.xxx`, world=(-8897.0, -178.3, 80.1), z=[80.1, 169.2])
        // must hit real abbey roof/floor geometry.
        let abbey_z = mgr.get_height(0, -8897.0, -178.3, 175.0, 100.0);
        assert!(
            abbey_z > 80.0 && abbey_z < 170.0,
            "expected real Northshire Abbey WMO height between 80 and 170, got {abbey_z}"
        );

        // Ray cutting straight through Northshire Abbey's solid stone walls
        // must be blocked by the parsed WMO geometry.
        let through_abbey = VMapLineOfSightQuery::from_world(
            0,
            Position::new(-8897.0, -230.0, 90.0, 0.0),
            Position::new(-8897.0, -135.0, 90.0, 0.0),
        );
        assert!(
            !mgr.is_in_line_of_sight(through_abbey),
            "ray cutting across Northshire Abbey building should be blocked by VMap"
        );
    }
}
