//! `GridMapTerrain` — a real, file-backed terrain provider for a single map id.
//!
//! Faithful port of the height-query half of C++ `TerrainInfo` (`TerrainMgr.cpp`)
//! for WoW 3.4.3: it owns the per-grid `.map` tiles for one map and answers
//! `GetGridHeight` / `GetStaticHeight` / `Map::GetHeight`, plus a narrow static
//! VMAP line-of-sight hook for `Map::isInLineOfSight`. It plugs into [`Map`]
//! through the [`TerrainGridLoader`] + [`MapWorldObjectEnvironment`] seams so the
//! `WorldObject -> WorldObjectEnvironment -> Map -> terrain` chain returns real
//! ground/LOS answers instead of the [`NoopTerrainGridLoader`] sentinel.
//!
//! Scope: grid terrain height is file-backed. Static VMAP LOS is delegated to a
//! provider seam because the BIH/VMO parser is not in this slice. Liquid level,
//! the dynamic GO-floor/LOS tree, and mmaps are out of scope here - exactly the
//! branches that, in C++, would otherwise contribute to
//! `GetStaticHeight`/`GetGameObjectFloor`/dynamic `LINEOFSIGHT_CHECK_GOBJECT`.
//! Missing providers collapse to "no value" or clear LOS the same way C++ does
//! when VMAP/liquid/GO LOS are disabled.
//!
//! [`Map`]: crate::map::Map
//! [`NoopTerrainGridLoader`]: crate::map::NoopTerrainGridLoader

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use wow_core::Position;
use wow_entities::{
    INVALID_HEIGHT, LineOfSightQuery, PhaseShift, WorldObject, WorldObjectHeightQuery,
};

use crate::grid_map::{GridMap, RawGridLiquidSampleLikeCpp};
use crate::map::{MapWorldObjectEnvironment, TerrainGridLoader};
use crate::vmap::{
    SharedStaticVMapLineOfSightProvider, VMapAreaAndLiquidData, VMapLineOfSightQuery,
};

// C++ Grids/GridDefines.h
const SIZE_OF_GRIDS: f32 = 533.333_3;
const CENTER_GRID_ID: i32 = 32;
const MAX_NUMBER_OF_GRIDS: i32 = 64;

/// C++ `VMAP_INVALID_HEIGHT_VALUE` (`IVMapManager.h`): the value returned for an
/// unknown height (distinct from the `INVALID_HEIGHT` *check* threshold).
pub const VMAP_INVALID_HEIGHT_VALUE: f32 = -200_000.0;

/// C++ `GROUND_HEIGHT_TOLERANCE` (`SharedDefines.h`): slack when deciding whether
/// the probe `z` is at/above the raw ground surface.
const GROUND_HEIGHT_TOLERANCE: f32 = 0.05;

/// C++ `DEFAULT_HEIGHT_SEARCH` (`MapDefines.h`): default downward search distance
/// for `TerrainInfo::GetStaticHeight`.
const DEFAULT_HEIGHT_SEARCH: f32 = 50.0;

/// File-backed terrain for one map id: a lazily-populated `[64][64]` grid of
/// `.map` height tiles read from `<data_dir>/maps/{mapId:04}_{gx:02}_{gy:02}.map`.
///
/// Mirrors `TerrainInfo`'s ownership: one instance per map id, shared across that
/// map's instances. Tiles load on first touch (C++ `GetGrid(..., loadIfMissing)`)
/// and also eagerly from [`TerrainGridLoader::load_map_and_vmap`] when the owning
/// [`Map`](crate::map::Map) activates a grid.
#[derive(Debug)]
pub struct GridMapTerrain {
    map_id: u32,
    data_dir: PathBuf,
    static_vmap_los: Option<SharedStaticVMapLineOfSightProvider>,
    /// Key = raw tile index `(gx, gy)`; value `Some` = loaded, `None` = tried and
    /// absent/invalid (cached negative so we do not re-stat every query). An
    /// absent key means "not yet attempted".
    grids: Mutex<HashMap<(i32, i32), Option<GridMap>>>,
}

impl GridMapTerrain {
    /// Build terrain for `map_id` rooted at `data_dir` (the `DataDir` config; the
    /// tiles live under `<data_dir>/maps/`). No I/O happens until the first query
    /// or grid load.
    #[must_use]
    pub fn new(map_id: u32, data_dir: impl AsRef<Path>) -> Self {
        Self {
            map_id,
            data_dir: data_dir.as_ref().to_path_buf(),
            static_vmap_los: None,
            grids: Mutex::new(HashMap::new()),
        }
    }

    /// Attach a static VMAP LOS provider. Without one, C++ `VMapManager2`'s
    /// disabled/missing-tree behavior is clear LOS.
    #[must_use]
    pub fn with_static_vmap_line_of_sight(
        mut self,
        provider: SharedStaticVMapLineOfSightProvider,
    ) -> Self {
        self.static_vmap_los = Some(provider);
        self
    }

    pub fn map_id(&self) -> u32 {
        self.map_id
    }

    /// Raw TrinityCore tile index for world `(x, y)` — `TerrainInfo::GetGrid`
    /// (`TerrainMgr.cpp:284`): `gx = (int)(CENTER_GRID_ID - x / SIZE_OF_GRIDS)`.
    fn tile_index(x: f32, y: f32) -> (i32, i32) {
        let gx = (CENTER_GRID_ID as f32 - x / SIZE_OF_GRIDS) as i32;
        let gy = (CENTER_GRID_ID as f32 - y / SIZE_OF_GRIDS) as i32;
        (gx, gy)
    }

    fn tile_path(&self, gx: i32, gy: i32) -> PathBuf {
        self.data_dir
            .join("maps")
            .join(format!("{:04}_{gx:02}_{gy:02}.map", self.map_id))
    }

    fn load_tile(&self, gx: i32, gy: i32) -> Option<GridMap> {
        if !(0..MAX_NUMBER_OF_GRIDS).contains(&gx) || !(0..MAX_NUMBER_OF_GRIDS).contains(&gy) {
            return None;
        }
        let bytes = std::fs::read(self.tile_path(gx, gy)).ok()?;
        GridMap::parse(&bytes)
    }

    /// Ensure the tile covering `(gx, gy)` is in the cache (positive or negative),
    /// then run `f` against it. Centralises the lazy-load + lock discipline.
    fn with_tile<R>(&self, gx: i32, gy: i32, f: impl FnOnce(Option<&GridMap>) -> R) -> R {
        let mut grids = self.grids.lock().expect("terrain grid cache poisoned");
        let entry = grids
            .entry((gx, gy))
            .or_insert_with(|| self.load_tile(gx, gy));
        f(entry.as_ref())
    }

    /// `TerrainInfo::GetGridHeight` (`TerrainMgr.cpp:687`): the raw `.map` surface
    /// height at `(x, y)`, or [`VMAP_INVALID_HEIGHT_VALUE`] when there is no tile.
    #[must_use]
    pub fn grid_height(&self, x: f32, y: f32) -> f32 {
        let (gx, gy) = Self::tile_index(x, y);
        self.with_tile(gx, gy, |tile| {
            tile.map_or(VMAP_INVALID_HEIGHT_VALUE, |gm| gm.get_height(x, y))
        })
    }

    /// Raw `.map` area id at `(x, y)` (`GridMap::getArea`), or `0` when absent.
    #[must_use]
    pub fn grid_area(&self, x: f32, y: f32) -> u16 {
        let (gx, gy) = Self::tile_index(x, y);
        self.with_tile(gx, gy, |tile| tile.map_or(0, |gm| gm.get_area(x, y)))
    }

    /// Static VMap WMO area, floor, and liquid query at world `(x, y, z)`
    /// (`VMapManager2::getAreaAndLiquidData`).
    #[must_use]
    pub fn vmap_area_and_liquid_data(&self, x: f32, y: f32, z: f32) -> VMapAreaAndLiquidData {
        self.static_vmap_los
            .as_ref()
            .map_or_else(VMapAreaAndLiquidData::default, |provider| {
                provider.get_area_and_liquid_data(self.map_id, x, y, z)
            })
    }

    /// Dynamic `GameObject` WMO area, floor, and liquid query at world `(x, y, z)`
    /// (`DynamicMapTree::getAreaAndLiquidData`).
    #[must_use]
    pub fn vmap_dynamic_area_and_liquid_data(
        &self,
        instance_id: u32,
        x: f32,
        y: f32,
        z: f32,
        phase_shift: &PhaseShift,
    ) -> VMapAreaAndLiquidData {
        self.static_vmap_los
            .as_ref()
            .map_or_else(VMapAreaAndLiquidData::default, |provider| {
                provider.get_dynamic_area_and_liquid_data(
                    self.map_id,
                    instance_id,
                    x,
                    y,
                    z,
                    phase_shift,
                )
            })
    }

    /// C++ `Map::GetGameObjectFloor` (`Map.h:461-464`) via `DynamicMapTree::getHeight`.
    #[must_use]
    pub fn gameobject_floor_like_cpp(
        &self,
        instance_id: u32,
        x: f32,
        y: f32,
        z: f32,
        max_search_dist: f32,
        phase_shift: &PhaseShift,
    ) -> f32 {
        self.static_vmap_los
            .as_ref()
            .map_or(VMAP_INVALID_HEIGHT_VALUE, |provider| {
                provider.get_dynamic_height(
                    self.map_id,
                    instance_id,
                    x,
                    y,
                    z,
                    max_search_dist,
                    phase_shift,
                )
            })
    }

    /// Access the attached static/dynamic VMap provider, if configured.
    #[must_use]
    pub fn static_vmap_provider(&self) -> Option<&SharedStaticVMapLineOfSightProvider> {
        self.static_vmap_los.as_ref()
    }

    /// Raw `.map` liquid sample at `(x, y, z)` (`GridMap::GetLiquidStatus` geometry).
    #[must_use]
    pub fn sample_liquid_raw(&self, x: f32, y: f32, z: f32) -> Option<RawGridLiquidSampleLikeCpp> {
        let (gx, gy) = Self::tile_index(x, y);
        self.with_tile(gx, gy, |tile| {
            tile.and_then(|gm| gm.sample_liquid_raw(x, y, z))
        })
    }

    /// `TerrainInfo::GetStaticHeight` (`TerrainMgr.cpp:695-732`): combines the
    /// raw `.map` surface height (accepted when probe `z >= grid_height -
    /// GROUND_HEIGHT_TOLERANCE`) with static VMap model height when a VMap
    /// provider is attached.
    #[must_use]
    pub fn static_height(&self, x: f32, y: f32, z: f32) -> f32 {
        self.static_height_with_options(x, y, z, true, DEFAULT_HEIGHT_SEARCH)
    }

    /// `TerrainInfo::GetStaticHeight(x, y, z, checkVMap, maxSearchDist)`
    /// (`TerrainMgr.cpp:695-732`).
    #[must_use]
    pub fn static_height_with_options(
        &self,
        x: f32,
        y: f32,
        z: f32,
        check_vmap: bool,
        max_search_dist: f32,
    ) -> f32 {
        let grid_height = self.grid_height(x, y);
        let map_height = if z >= grid_height - GROUND_HEIGHT_TOLERANCE {
            grid_height
        } else {
            VMAP_INVALID_HEIGHT_VALUE
        };

        let vmap_height = if check_vmap {
            self.static_vmap_los
                .as_ref()
                .map_or(VMAP_INVALID_HEIGHT_VALUE, |provider| {
                    provider.get_height(self.map_id, x, y, z, max_search_dist)
                })
        } else {
            VMAP_INVALID_HEIGHT_VALUE
        };

        if vmap_height > INVALID_HEIGHT {
            if map_height > INVALID_HEIGHT {
                if vmap_height > map_height || (map_height - z).abs() > (vmap_height - z).abs() {
                    return vmap_height;
                }
                return map_height;
            }
            return vmap_height;
        }

        map_height
    }
}

impl TerrainGridLoader for GridMapTerrain {
    fn load_map_and_vmap(&mut self, grid_x: u32, grid_y: u32) {
        // `Map::ensure_grid_created` passes the un-flipped raw tile indices
        // (`terrain_grid_coords`), i.e. the same `(gx, gy)` the lazy path derives
        // from world `(x, y)`. Populate the cache eagerly (C++ `LoadMapAndVMap`).
        let (gx, gy) = (grid_x as i32, grid_y as i32);
        {
            let mut grids = self.grids.lock().expect("terrain grid cache poisoned");
            grids
                .entry((gx, gy))
                .or_insert_with(|| self.load_tile(gx, gy));
        }
        if let Some(static_vmap) = &self.static_vmap_los {
            static_vmap.load_tile(self.map_id, gx, gy);
        }
    }

    fn unload_map(&mut self, grid_x: u32, grid_y: u32) {
        let mut grids = self.grids.lock().expect("terrain grid cache poisoned");
        grids.remove(&(grid_x as i32, grid_y as i32));
    }
}

impl MapWorldObjectEnvironment for GridMapTerrain {
    fn line_of_sight(&self, query: LineOfSightQuery<'_>) -> bool {
        // C++ `Map::isInLineOfSight` (`Map.cpp:1749-1758`):
        // 1. Static VMAP check first; identical endpoints short-circuit to clear.
        // 2. Dynamic `GameObject` tree check when `query.options.check_dynamic`
        //    (`LINEOFSIGHT_CHECK_GOBJECT`) is enabled.
        let Some(static_vmap_los) = &self.static_vmap_los else {
            return true;
        };

        let vmap_query =
            VMapLineOfSightQuery::from_world(self.map_id, query.from.position, query.to.position);
        if vmap_query.same_internal_position_like_cpp() {
            return true;
        }

        if !static_vmap_los.is_in_line_of_sight(vmap_query) {
            return false;
        }

        if query.options.check_dynamic
            && !static_vmap_los.is_in_dynamic_line_of_sight(
                self.map_id,
                query.source.instance_id(),
                query.from.position,
                query.to.position,
                query.source.phase_shift(),
            )
        {
            return false;
        }

        true
    }

    fn map_height(
        &self,
        object: &WorldObject,
        x: f32,
        y: f32,
        z: f32,
        query: WorldObjectHeightQuery,
    ) -> f32 {
        // Exact C++ `Map::GetHeight = max(GetStaticHeight, GetGameObjectFloor)` (`Map.h:289`).
        let static_height =
            self.static_height_with_options(x, y, z, query.vmap, query.distance_to_search);
        let go_floor = self.gameobject_floor_like_cpp(
            object.instance_id(),
            x,
            y,
            z,
            query.distance_to_search,
            object.phase_shift(),
        );
        static_height.max(go_floor)
    }

    fn floor_z(&self, object: &WorldObject, position: Position, max_search_dist: f32) -> f32 {
        // Exact C++ `Map::GetGameObjectFloor` (`Map.h:461-464`): returns `INVALID_HEIGHT`
        // when no dynamic GO floor is found so `WorldObject::get_floor_z` falls back to
        // `static_floor_z`.
        let go_floor = self.gameobject_floor_like_cpp(
            object.instance_id(),
            position.x,
            position.y,
            position.z,
            max_search_dist,
            object.phase_shift(),
        );
        if go_floor > INVALID_HEIGHT {
            go_floor
        } else {
            INVALID_HEIGHT
        }
    }
}

impl GridMapTerrain {
    /// C++ `Map::isInLineOfSight(x1, y1, z1, x2, y2, z2)` between two already-offset
    /// world positions (`Object.cpp:3415`, `PathGenerator.cpp:1022`), checking static VMap
    /// and default-phase dynamic `GameObject` collision on instance 0.
    #[must_use]
    pub fn line_of_sight_between_positions_like_cpp(&self, from: Position, to: Position) -> bool {
        self.line_of_sight_between_positions_with_dynamic_like_cpp(
            0,
            from,
            to,
            &PhaseShift::default(),
            true,
            true,
        )
    }

    /// C++ `Map::isInLineOfSight(phaseShift, x1, y1, z1, x2, y2, z2, checks)` with
    /// explicit instance, phase shift, and static/dynamic check flags.
    #[must_use]
    pub fn line_of_sight_between_positions_with_dynamic_like_cpp(
        &self,
        instance_id: u32,
        from: Position,
        to: Position,
        phase_shift: &PhaseShift,
        check_vmap: bool,
        check_gobject: bool,
    ) -> bool {
        let Some(static_vmap_los) = &self.static_vmap_los else {
            return true;
        };
        let vmap_query = VMapLineOfSightQuery::from_world(self.map_id, from, to);
        if vmap_query.same_internal_position_like_cpp() {
            return true;
        }
        if check_vmap && !static_vmap_los.is_in_line_of_sight(vmap_query) {
            return false;
        }
        if check_gobject
            && !static_vmap_los.is_in_dynamic_line_of_sight(
                self.map_id,
                instance_id,
                from,
                to,
                phase_shift,
            )
        {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use wow_constants::{TypeId, TypeMask};
    use wow_entities::LineOfSightOptions;

    const Z_PROBE: f32 = 100_000.0; // MAX_HEIGHT-ish: always "above ground".

    #[derive(Debug)]
    struct RecordingStaticVMapLos {
        result: bool,
        calls: std::sync::Mutex<Vec<VMapLineOfSightQuery>>,
    }

    impl RecordingStaticVMapLos {
        fn new(result: bool) -> Self {
            Self {
                result,
                calls: std::sync::Mutex::new(Vec::new()),
            }
        }
    }

    impl crate::vmap::StaticVMapLineOfSightProvider for RecordingStaticVMapLos {
        fn is_in_line_of_sight(&self, query: VMapLineOfSightQuery) -> bool {
            self.calls
                .lock()
                .expect("recording vmap LOS calls poisoned")
                .push(query);
            self.result
        }
    }

    fn player_world_object_at(position: Position) -> WorldObject {
        let mut object = WorldObject::new(false, TypeId::Player, TypeMask::PLAYER | TypeMask::UNIT);
        object.relocate(position);
        object
    }

    /// Unique scratch dir per test; cleaned on drop.
    struct TempMapsDir(PathBuf);

    impl TempMapsDir {
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("rustycore_terrain_test_{}_{n}", std::process::id()));
            std::fs::create_dir_all(dir.join("maps")).expect("create temp maps dir");
            Self(dir)
        }

        fn write_tile(&self, map_id: u32, gx: i32, gy: i32, bytes: &[u8]) {
            let path = self
                .0
                .join("maps")
                .join(format!("{map_id:04}_{gx:02}_{gy:02}.map"));
            std::fs::write(path, bytes).expect("write tile");
        }
    }

    impl Drop for TempMapsDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A constant-height float `.map` tile (flat surface at `height`).
    fn constant_float_tile(height: f32) -> Vec<u8> {
        const V9: usize = 129 * 129;
        const V8: usize = 128 * 128;
        let height_off = 44u32;
        let mut b = Vec::new();
        b.extend_from_slice(b"MAPS");
        b.extend_from_slice(&10u32.to_le_bytes()); // version
        b.extend_from_slice(&0u32.to_le_bytes()); // build
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapOffset
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapSize
        b.extend_from_slice(&height_off.to_le_bytes()); // heightMapOffset
        for _ in 0..5 {
            b.extend_from_slice(&0u32.to_le_bytes()); // height/liquid/holes offsets+sizes
        }
        b.extend_from_slice(b"MHGT");
        b.extend_from_slice(&0u32.to_le_bytes()); // flags = float
        b.extend_from_slice(&height.to_le_bytes()); // gridHeight
        b.extend_from_slice(&height.to_le_bytes()); // gridMaxHeight
        for _ in 0..V9 {
            b.extend_from_slice(&height.to_le_bytes());
        }
        for _ in 0..V8 {
            b.extend_from_slice(&height.to_le_bytes());
        }
        b
    }

    #[test]
    fn missing_tile_returns_invalid_sentinel() {
        let dir = TempMapsDir::new();
        let terrain = GridMapTerrain::new(0, &dir.0);
        // No file on disk → GetGridHeight returns the VMap-invalid sentinel.
        assert_eq!(terrain.grid_height(0.0, 0.0), VMAP_INVALID_HEIGHT_VALUE);
        // static_height likewise has no candidate.
        assert_eq!(
            terrain.static_height(0.0, 0.0, Z_PROBE),
            VMAP_INVALID_HEIGHT_VALUE
        );
    }

    #[test]
    fn loads_correct_tile_for_world_position() {
        // World (0,0) → raw tile index (32,32).
        let dir = TempMapsDir::new();
        dir.write_tile(0, 32, 32, &constant_float_tile(57.25));
        let terrain = GridMapTerrain::new(0, &dir.0);
        assert!((terrain.grid_height(0.0, 0.0) - 57.25).abs() < 1e-2);
    }

    #[test]
    fn static_height_rejects_probe_below_ground() {
        let dir = TempMapsDir::new();
        dir.write_tile(0, 32, 32, &constant_float_tile(50.0));
        let terrain = GridMapTerrain::new(0, &dir.0);
        // Probe well above ground → ground accepted.
        assert!((terrain.static_height(0.0, 0.0, 60.0) - 50.0).abs() < 1e-2);
        // Probe well below ground → C++ leaves mapHeight invalid.
        assert_eq!(
            terrain.static_height(0.0, 0.0, 10.0),
            VMAP_INVALID_HEIGHT_VALUE
        );
        // Within tolerance band → still accepted.
        assert!((terrain.static_height(0.0, 0.0, 50.0 - 0.04) - 50.0).abs() < 1e-2);
    }

    #[test]
    fn eager_load_then_unload_via_loader_seam() {
        let dir = TempMapsDir::new();
        dir.write_tile(0, 32, 32, &constant_float_tile(12.0));
        let mut terrain = GridMapTerrain::new(0, &dir.0);
        // Eager load (raw indices, as Map::ensure_grid_created supplies).
        terrain.load_map_and_vmap(32, 32);
        assert!((terrain.grid_height(0.0, 0.0) - 12.0).abs() < 1e-2);
        // Unload drops the cache entry; a fresh query re-reads from disk.
        terrain.unload_map(32, 32);
        assert!((terrain.grid_height(0.0, 0.0) - 12.0).abs() < 1e-2);
    }

    #[test]
    fn map_height_env_seam_returns_ground() {
        let dir = TempMapsDir::new();
        dir.write_tile(0, 32, 32, &constant_float_tile(33.0));
        let terrain = GridMapTerrain::new(0, &dir.0);
        let object = WorldObject::new(true, TypeId::Unit, TypeMask::UNIT);
        let h = terrain.map_height(
            &object,
            0.0,
            0.0,
            Z_PROBE,
            WorldObjectHeightQuery::default(),
        );
        assert!((h - 33.0).abs() < 1e-2);
    }

    #[test]
    fn line_of_sight_without_vmap_provider_reports_clear_like_cpp_disabled_vmap() {
        let dir = TempMapsDir::new();
        let terrain = GridMapTerrain::new(0, &dir.0);
        let source = player_world_object_at(Position::new(1.0, 2.0, 3.0, 0.0));
        let query = LineOfSightQuery::to_position_like_cpp(
            &source,
            Position::new(4.0, 5.0, 6.0, 0.0),
            LineOfSightOptions::default(),
        );

        assert!(terrain.line_of_sight(query));
    }

    #[test]
    fn line_of_sight_delegates_clear_result_to_static_vmap_provider_like_cpp() {
        let dir = TempMapsDir::new();
        let provider = Arc::new(RecordingStaticVMapLos::new(true));
        let shared_provider: crate::vmap::SharedStaticVMapLineOfSightProvider = provider.clone();
        let terrain =
            GridMapTerrain::new(571, &dir.0).with_static_vmap_line_of_sight(shared_provider);
        let source = player_world_object_at(Position::new(10.0, 20.0, 30.0, 0.0));
        let query = LineOfSightQuery::to_position_like_cpp(
            &source,
            Position::new(15.0, 25.0, 35.0, 0.0),
            LineOfSightOptions::default(),
        );

        assert!(terrain.line_of_sight(query));
        let calls = provider
            .calls
            .lock()
            .expect("recording vmap LOS calls poisoned");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].map_id, 571);
        assert_eq!(calls[0].from.world.x, 10.0);
        assert_eq!(calls[0].from.world.y, 20.0);
        assert_eq!(calls[0].from.world.z, 30.0);
        assert_eq!(calls[0].to.world.x, 15.0);
        assert_eq!(calls[0].to.world.y, 25.0);
        assert_eq!(calls[0].to.world.z, 35.0);
    }

    #[test]
    fn line_of_sight_delegates_blocking_geometry_to_static_vmap_provider_like_cpp() {
        let dir = TempMapsDir::new();
        let provider = Arc::new(RecordingStaticVMapLos::new(false));
        let shared_provider: crate::vmap::SharedStaticVMapLineOfSightProvider = provider.clone();
        let terrain =
            GridMapTerrain::new(0, &dir.0).with_static_vmap_line_of_sight(shared_provider);
        let source = player_world_object_at(Position::new(-1.0, -2.0, 3.0, 0.0));
        let query = LineOfSightQuery::to_position_like_cpp(
            &source,
            Position::new(-4.0, -5.0, 6.0, 0.0),
            LineOfSightOptions::default(),
        );

        assert!(!terrain.line_of_sight(query));
        assert_eq!(
            provider
                .calls
                .lock()
                .expect("recording vmap LOS calls poisoned")
                .len(),
            1
        );
    }

    #[test]
    fn line_of_sight_same_endpoint_skips_static_vmap_provider_like_cpp() {
        let dir = TempMapsDir::new();
        let provider = Arc::new(RecordingStaticVMapLos::new(false));
        let shared_provider: crate::vmap::SharedStaticVMapLineOfSightProvider = provider.clone();
        let terrain =
            GridMapTerrain::new(0, &dir.0).with_static_vmap_line_of_sight(shared_provider);
        let source = player_world_object_at(Position::new(7.0, 8.0, 9.0, 0.0));
        let query = LineOfSightQuery::to_position_like_cpp(
            &source,
            Position::new(7.0, 8.0, 9.0, 2.0),
            LineOfSightOptions::default(),
        );

        assert!(terrain.line_of_sight(query));
        assert!(
            provider
                .calls
                .lock()
                .expect("recording vmap LOS calls poisoned")
                .is_empty()
        );
    }

    /// Real-data smoke check (not run in CI — needs the server's `DataDir`).
    /// Run with: `cargo test -p wow-map --lib terrain::tests::real_map -- --ignored --nocapture`.
    /// Validates the parser + height query against actual extracted `.map` tiles:
    /// the human start in Elwynn Forest (map 0, ~(-8949.95, -132.49)) sits on
    /// ground near Z≈83.5 in retail/TC data.
    #[test]
    #[ignore = "requires real DataDir at /home/server/woltk-server-core/Data"]
    fn real_map_tile_returns_plausible_ground_height() {
        let data_dir = "/home/server/woltk-server-core/Data";
        let terrain = GridMapTerrain::new(0, data_dir);
        let (x, y) = (-8949.95_f32, -132.49_f32);
        let h = terrain.grid_height(x, y);
        eprintln!("REAL map0 grid_height({x}, {y}) = {h}");
        assert!(
            h > 70.0 && h < 100.0,
            "Elwynn human-start ground should be ~83.5, got {h}"
        );
        // GetStaticHeight from above ground accepts the surface.
        let sh = terrain.static_height(x, y, h + 5.0);
        eprintln!("REAL map0 static_height(probe={}) = {sh}", h + 5.0);
        assert!((sh - h).abs() < 1e-2);
    }

    #[test]
    fn out_of_range_world_position_is_safe() {
        let dir = TempMapsDir::new();
        let terrain = GridMapTerrain::new(0, &dir.0);
        // Absurd coordinate → tile index outside [0,64); must not panic.
        assert_eq!(
            terrain.grid_height(1.0e9, -1.0e9),
            VMAP_INVALID_HEIGHT_VALUE
        );
    }
}
