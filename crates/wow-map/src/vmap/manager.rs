//! File-backed static VMap tree (`StaticMapTree`) and manager
//! (`StaticVMapManager`), implementing C++ `VMapManager2` / `StaticMapTree`
//! for static LOS and model height queries.
//!
//! C++ anchors:
//! - `common/Collision/Maps/MapTree.cpp` (`StaticMapTree`)
//! - `common/Collision/Management/VMapManager2.cpp` (`VMapManager2`)
//! - `common/Collision/Management/VMapManager2.h` (`DisableTypes`)

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use wow_core::{ObjectGuid, Position};
use wow_entities::PhaseShift;

use super::bih::{Bih, read_chunk, read_u32};
use super::dynamic_tree::{
    DynamicGameObjectSnapshotLikeCpp, DynamicMapTree, GameObjectModel, GameObjectModelList,
};
use super::location::{LocationInfo, VMapAreaAndLiquidData, VMapAreaInfo, VMapLiquidInfo};
use super::math::{Ray, Vec3};
use super::model::{ModelIgnoreFlags, ModelInstance, ModelSpawn, VMAP_MAGIC, WorldModel};
use super::{StaticVMapLineOfSightProvider, VMapLineOfSightQuery, VMapPosition};
use crate::terrain::VMAP_INVALID_HEIGHT_VALUE;

/// C++ `VMAP::DisableTypes` (`VMapManager2.h:57-63`).
pub const VMAP_DISABLE_AREAFLAG: u8 = 0x1;
pub const VMAP_DISABLE_HEIGHT: u8 = 0x2;
pub const VMAP_DISABLE_LOS: u8 = 0x4;
pub const VMAP_DISABLE_LIQUIDSTATUS: u8 = 0x8;

const SIZE_OF_GRIDS: f32 = 533.333_3;
const CENTER_GRID_ID: i32 = 32;
const MAX_NUMBER_OF_GRIDS: i32 = 64;
/// Guard against pathological rays spanning the entire world triggering
/// hundreds of synchronous tile loads in one LOS call.
const MAX_LAZY_TILE_SPAN_PER_AXIS: i32 = 8;

/// C++ `VMAP::StaticMapTree` (`MapTree.h`, `MapTree.cpp`).
#[derive(Debug)]
pub struct StaticMapTree {
    map_id: u32,
    pub(super) tree: Bih,
    pub(super) tree_values: Vec<ModelInstance>,
    spawn_indices: HashMap<u32, usize>,
    loaded_tiles: HashMap<u32, bool>,
    loaded_spawns: HashMap<usize, u32>,
}

impl StaticMapTree {
    /// C++ `StaticMapTree::packTileID` (`MapTree.h:81`).
    #[must_use]
    pub const fn pack_tile_id(tile_x: u32, tile_y: u32) -> u32 {
        (tile_x << 16) | tile_y
    }

    /// C++ `VMapManager2::getMapFileName` (`VMapManager2.cpp:103-110`).
    #[must_use]
    pub fn map_file_name(map_id: u32) -> String {
        format!("{map_id:04}.vmtree")
    }

    /// Exact port of `StaticMapTree::getTileFileName` (`MapTree.cpp:89-97`):
    /// note `tileY` comes BEFORE `tileX` (`{mapId:04}_{tileY:02}_{tileX:02}.vmtile`).
    #[must_use]
    pub fn tile_file_name(map_id: u32, tile_x: u32, tile_y: u32) -> String {
        format!("{map_id:04}_{tile_y:02}_{tile_x:02}.vmtile")
    }

    /// Exact port of `StaticMapTree::InitMap` (`MapTree.cpp:307-348`).
    pub fn init_from_bytes(map_id: u32, bytes: &[u8]) -> io::Result<Self> {
        let mut cursor = Cursor::new(bytes);
        if !read_chunk(&mut cursor, VMAP_MAGIC)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "VMAP version mismatch in .vmtree",
            ));
        }
        if !read_chunk(&mut cursor, b"NODE")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected NODE chunk in .vmtree",
            ));
        }
        let tree = Bih::read_from_reader(&mut cursor)?;
        let n_tree_values = tree.prim_count();

        if !read_chunk(&mut cursor, b"SIDX")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected SIDX chunk in .vmtree",
            ));
        }
        let spawn_indices_size = read_u32(&mut cursor)? as usize;
        let mut spawn_indices = HashMap::with_capacity(spawn_indices_size);
        for i in 0..spawn_indices_size {
            let spawn_id = read_u32(&mut cursor)?;
            spawn_indices.insert(spawn_id, i);
        }

        Ok(Self {
            map_id,
            tree,
            tree_values: vec![ModelInstance::default(); n_tree_values],
            spawn_indices,
            loaded_tiles: HashMap::new(),
            loaded_spawns: HashMap::new(),
        })
    }

    #[must_use]
    pub fn has_attempted_tile(&self, tile_x: u32, tile_y: u32) -> bool {
        self.loaded_tiles
            .contains_key(&Self::pack_tile_id(tile_x, tile_y))
    }

    #[must_use]
    pub fn num_loaded_tiles(&self) -> usize {
        self.loaded_tiles.len()
    }

    pub fn mark_tile_missing(&mut self, tile_x: u32, tile_y: u32) {
        self.loaded_tiles
            .insert(Self::pack_tile_id(tile_x, tile_y), false);
    }

    /// Exact port of `StaticMapTree::LoadMapTile` (`MapTree.cpp:367-448`).
    pub fn load_tile_from_bytes<F>(
        &mut self,
        tile_x: u32,
        tile_y: u32,
        used_map_id: u32,
        bytes: &[u8],
        mut acquire_model: F,
    ) -> io::Result<()>
    where
        F: FnMut(&str, u32) -> Option<Arc<WorldModel>>,
    {
        let tile_id = Self::pack_tile_id(tile_x, tile_y);
        if self.loaded_tiles.contains_key(&tile_id) {
            return Ok(());
        }

        let mut cursor = Cursor::new(bytes);
        if !read_chunk(&mut cursor, VMAP_MAGIC)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "VMAP version mismatch in .vmtile",
            ));
        }

        let num_spawns = read_u32(&mut cursor)?;
        for _ in 0..num_spawns {
            let spawn = ModelSpawn::read_from_reader(&mut cursor)?;
            let model = acquire_model(&spawn.name, u32::from(spawn.flags));
            if let Some(&referenced_val) = self.spawn_indices.get(&spawn.id) {
                if referenced_val >= self.tree_values.len() {
                    continue;
                }
                let entry = self.loaded_spawns.entry(referenced_val).or_insert(0);
                if *entry == 0 {
                    self.tree_values[referenced_val] = ModelInstance::from_spawn(&spawn, model);
                }
                *entry += 1;
            } else if used_map_id == self.map_id {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "invalid tree element (spawn {}) in map {} tile ({tile_x}, {tile_y})",
                        spawn.id, self.map_id
                    ),
                ));
            }
        }

        self.loaded_tiles.insert(tile_id, true);
        Ok(())
    }

    /// Exact port of `StaticMapTree::UnloadMapTile` (`MapTree.cpp:452-506`).
    pub fn unload_tile_from_bytes(&mut self, tile_x: u32, tile_y: u32, bytes: Option<&[u8]>) {
        let tile_id = Self::pack_tile_id(tile_x, tile_y);
        let Some(had_file) = self.loaded_tiles.remove(&tile_id) else {
            return;
        };
        if !had_file {
            return;
        }
        let Some(bytes) = bytes else {
            return;
        };
        let mut cursor = Cursor::new(bytes);
        if !read_chunk(&mut cursor, VMAP_MAGIC).unwrap_or(false) {
            return;
        }
        let Ok(num_spawns) = read_u32(&mut cursor) else {
            return;
        };
        for _ in 0..num_spawns {
            let Ok(spawn) = ModelSpawn::read_from_reader(&mut cursor) else {
                break;
            };
            if let Some(&referenced_val) = self.spawn_indices.get(&spawn.id)
                && let Some(count) = self.loaded_spawns.get_mut(&referenced_val)
            {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    if let Some(inst) = self.tree_values.get_mut(referenced_val) {
                        inst.set_unloaded();
                    }
                    self.loaded_spawns.remove(&referenced_val);
                }
            }
        }
    }

    fn get_intersection_time(
        &self,
        ray: &Ray,
        max_dist: &mut f32,
        stop_at_first_hit: bool,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        let mut distance = *max_dist;
        let mut hit = false;
        self.tree.intersect_ray(
            ray,
            &mut distance,
            stop_at_first_hit,
            |r, entry, dist, stop| {
                if let Some(inst) = self.tree_values.get(entry as usize)
                    && inst.intersect_ray(r, dist, stop, ignore_flags)
                {
                    hit = true;
                    return true;
                }
                false
            },
        );
        if hit {
            *max_dist = distance;
        }
        hit
    }

    /// Exact port of `StaticMapTree::isInLineOfSight` (`MapTree.cpp:155-173`).
    #[must_use]
    pub fn is_in_line_of_sight(
        &self,
        pos1: Vec3,
        pos2: Vec3,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        let diff = pos2 - pos1;
        let mut max_dist = diff.magnitude();
        if max_dist == f32::MAX || !max_dist.is_finite() {
            return false;
        }
        if max_dist < 1e-10 {
            return true;
        }
        let dir = diff * (1.0 / max_dist);
        let ray = Ray::new(pos1, dir);
        !self.get_intersection_time(&ray, &mut max_dist, true, ignore_flags)
    }

    /// Exact port of `StaticMapTree::getHeight` (`MapTree.cpp:225-236`).
    #[must_use]
    pub fn get_height(&self, pos: Vec3, max_search_dist: f32) -> f32 {
        let ray = Ray::new(pos, Vec3::new(0.0, 0.0, -1.0));
        let mut max_dist = max_search_dist;
        if self.get_intersection_time(&ray, &mut max_dist, false, ModelIgnoreFlags::Nothing) {
            pos.z - max_dist
        } else {
            VMAP_INVALID_HEIGHT_VALUE
        }
    }

    /// Exact port of `StaticMapTree::getObjectHitPos` (`MapTree.cpp:180-221`).
    #[must_use]
    pub fn get_object_hit_pos(&self, pos1: Vec3, pos2: Vec3, modify_dist: f32) -> (bool, Vec3) {
        let diff = pos2 - pos1;
        let max_dist = diff.magnitude();
        if !max_dist.is_finite() || max_dist < 1e-10 {
            return (false, pos2);
        }
        let dir = diff * (1.0 / max_dist);
        let ray = Ray::new(pos1, dir);
        let mut dist = max_dist;
        if self.get_intersection_time(&ray, &mut dist, false, ModelIgnoreFlags::Nothing) {
            let mut hit_pos = pos1 + dir * dist;
            if modify_dist < 0.0 {
                if (hit_pos - pos1).magnitude() > -modify_dist {
                    hit_pos = hit_pos + dir * modify_dist;
                } else {
                    hit_pos = pos1;
                }
            } else {
                hit_pos = hit_pos + dir * modify_dist;
            }
            (true, hit_pos)
        } else {
            (false, pos2)
        }
    }
}

type VMapDisablePredicate = Arc<dyn Fn(u32, u8) -> bool + Send + Sync>;

/// File-backed static VMap manager mirroring C++ `VMAP::VMapManager2`
/// (`VMapManager2.cpp`): lazily loads `.vmtree`, `.vmtile`, and `.vmo` files
/// from `<data_dir>/vmaps`, caches parsed `WorldModel`s across tiles/maps, and
/// answers static LOS and model-height queries.
pub struct StaticVMapManager {
    vmaps_dir: PathBuf,
    enable_los: bool,
    enable_height: bool,
    check_gobject_los: bool,
    disable_checker: Option<VMapDisablePredicate>,
    parent_maps: HashMap<u32, u32>,
    trees: Mutex<HashMap<u32, Option<StaticMapTree>>>,
    models: Mutex<HashMap<String, Option<Arc<WorldModel>>>>,
    gameobject_models: OnceLock<Option<Arc<GameObjectModelList>>>,
    dynamic_trees: Mutex<HashMap<(u32, u32), DynamicMapTree>>,
}

impl fmt::Debug for StaticVMapManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StaticVMapManager")
            .field("vmaps_dir", &self.vmaps_dir)
            .field("enable_los", &self.enable_los)
            .field("enable_height", &self.enable_height)
            .field("check_gobject_los", &self.check_gobject_los)
            .finish()
    }
}

impl StaticVMapManager {
    #[must_use]
    pub fn new(vmaps_dir: impl AsRef<Path>, enable_los: bool, enable_height: bool) -> Self {
        Self {
            vmaps_dir: vmaps_dir.as_ref().to_path_buf(),
            enable_los,
            enable_height,
            check_gobject_los: true,
            disable_checker: None,
            parent_maps: HashMap::new(),
            trees: Mutex::new(HashMap::new()),
            models: Mutex::new(HashMap::new()),
            gameobject_models: OnceLock::new(),
            dynamic_trees: Mutex::new(HashMap::new()),
        }
    }

    #[must_use]
    pub fn with_check_gobject_los(mut self, check_gobject_los: bool) -> Self {
        self.check_gobject_los = check_gobject_los;
        self
    }

    #[must_use]
    pub fn with_gameobject_model_list(self, list: Arc<GameObjectModelList>) -> Self {
        let _ = self.gameobject_models.set(Some(list));
        self
    }

    fn gameobject_model_list(&self) -> Option<&Arc<GameObjectModelList>> {
        self.gameobject_models
            .get_or_init(|| {
                let dtree_path = self.vmaps_dir.join("GameObjectModels.dtree");
                GameObjectModelList::load_from_file(&dtree_path)
                    .ok()
                    .map(Arc::new)
            })
            .as_ref()
    }

    #[must_use]
    pub fn with_disable_checker<F>(mut self, checker: F) -> Self
    where
        F: Fn(u32, u8) -> bool + Send + Sync + 'static,
    {
        self.disable_checker = Some(Arc::new(checker));
        self
    }

    #[must_use]
    pub fn with_parent_maps(mut self, parent_maps: HashMap<u32, u32>) -> Self {
        self.parent_maps = parent_maps;
        self
    }

    fn is_disabled_for(&self, map_id: u32, flags: u8) -> bool {
        self.disable_checker
            .as_ref()
            .is_some_and(|checker| checker(map_id, flags))
    }

    fn tile_index_for_world(x: f32, y: f32) -> (i32, i32) {
        let gx = (CENTER_GRID_ID as f32 - x / SIZE_OF_GRIDS) as i32;
        let gy = (CENTER_GRID_ID as f32 - y / SIZE_OF_GRIDS) as i32;
        (gx, gy)
    }

    fn acquire_model(&self, name: &str, flags: u32) -> Option<Arc<WorldModel>> {
        {
            let cache = self.models.lock().expect("vmap model cache poisoned");
            if let Some(existing) = cache.get(name) {
                return existing.clone();
            }
        }

        let model_path = self.vmaps_dir.join(format!("{name}.vmo"));
        let loaded = WorldModel::read_from_file(&model_path, name.to_owned(), flags)
            .ok()
            .map(Arc::new);

        let mut cache = self.models.lock().expect("vmap model cache poisoned");
        cache
            .entry(name.to_owned())
            .or_insert_with(|| loaded.clone())
            .clone()
    }

    fn open_tile_bytes(&self, map_id: u32, tile_x: u32, tile_y: u32) -> Option<(u32, Vec<u8>)> {
        let primary = self
            .vmaps_dir
            .join(StaticMapTree::tile_file_name(map_id, tile_x, tile_y));
        if let Ok(bytes) = std::fs::read(&primary) {
            return Some((map_id, bytes));
        }

        let mut current = map_id;
        let mut depth = 0usize;
        while let Some(&parent) = self.parent_maps.get(&current) {
            depth += 1;
            if depth > 8 || parent == current {
                break;
            }
            let path = self
                .vmaps_dir
                .join(StaticMapTree::tile_file_name(parent, tile_x, tile_y));
            if let Ok(bytes) = std::fs::read(&path) {
                return Some((parent, bytes));
            }
            current = parent;
        }
        None
    }

    fn ensure_tree_and_tiles_loaded(&self, map_id: u32, tiles: &[(i32, i32)]) -> bool {
        let mut trees = self.trees.lock().expect("vmap tree cache poisoned");
        let entry = trees.entry(map_id).or_insert_with(|| {
            let tree_path = self.vmaps_dir.join(StaticMapTree::map_file_name(map_id));
            let bytes = std::fs::read(&tree_path).ok()?;
            StaticMapTree::init_from_bytes(map_id, &bytes).ok()
        });

        let Some(tree) = entry.as_mut() else {
            return false;
        };

        for &(gx, gy) in tiles {
            if !(0..MAX_NUMBER_OF_GRIDS).contains(&gx) || !(0..MAX_NUMBER_OF_GRIDS).contains(&gy) {
                continue;
            }
            let (tx, ty) = (gx as u32, gy as u32);
            if tree.has_attempted_tile(tx, ty) {
                continue;
            }
            if let Some((used_map_id, bytes)) = self.open_tile_bytes(map_id, tx, ty) {
                if tree
                    .load_tile_from_bytes(tx, ty, used_map_id, &bytes, |name, flags| {
                        self.acquire_model(name, flags)
                    })
                    .is_err()
                {
                    tree.mark_tile_missing(tx, ty);
                }
            } else {
                tree.mark_tile_missing(tx, ty);
            }
        }

        true
    }

    fn collect_segment_tiles(from: VMapPosition, to: VMapPosition) -> Vec<(i32, i32)> {
        let (gx1, gy1) = Self::tile_index_for_world(from.x, from.y);
        let (gx2, gy2) = Self::tile_index_for_world(to.x, to.y);
        let min_gx = gx1.min(gx2).max(0);
        let max_gx = gx1
            .max(gx2)
            .min(MAX_NUMBER_OF_GRIDS - 1)
            .min(min_gx + MAX_LAZY_TILE_SPAN_PER_AXIS);
        let min_gy = gy1.min(gy2).max(0);
        let max_gy = gy1
            .max(gy2)
            .min(MAX_NUMBER_OF_GRIDS - 1)
            .min(min_gy + MAX_LAZY_TILE_SPAN_PER_AXIS);

        let mut tiles = Vec::new();
        for gx in min_gx..=max_gx {
            for gy in min_gy..=max_gy {
                tiles.push((gx, gy));
            }
        }
        tiles
    }

    /// Query `StaticMapTree::getObjectHitPos` in world coordinates
    /// (`VMapManager2::getObjectHitPos`, `VMapManager2.cpp:192-216`).
    #[must_use]
    pub fn get_object_hit_pos(
        &self,
        map_id: u32,
        from: VMapPosition,
        to: VMapPosition,
        modify_dist: f32,
    ) -> (bool, VMapPosition) {
        if !self.enable_los || self.is_disabled_for(map_id, VMAP_DISABLE_LOS) {
            return (false, to);
        }
        let tiles = Self::collect_segment_tiles(from, to);
        if !self.ensure_tree_and_tiles_loaded(map_id, &tiles) {
            return (false, to);
        }
        let from_int = from.to_internal_rep_like_cpp();
        let to_int = to.to_internal_rep_like_cpp();
        let trees = self.trees.lock().expect("vmap tree cache poisoned");
        let Some(Some(tree)) = trees.get(&map_id) else {
            return (false, to);
        };
        let (hit, result_int) = tree.get_object_hit_pos(
            Vec3::new(from_int.x, from_int.y, from_int.z),
            Vec3::new(to_int.x, to_int.y, to_int.z),
            modify_dist,
        );
        let world = VMapPosition {
            x: result_int.x,
            y: result_int.y,
            z: result_int.z,
        }
        .to_internal_rep_like_cpp();
        (hit, world)
    }
}

impl StaticVMapLineOfSightProvider for StaticVMapManager {
    fn is_in_line_of_sight(&self, query: VMapLineOfSightQuery) -> bool {
        if !self.enable_los
            || self.is_disabled_for(query.map_id, VMAP_DISABLE_LOS)
            || query.same_internal_position_like_cpp()
        {
            return true;
        }

        let tiles = Self::collect_segment_tiles(query.from.world, query.to.world);
        if !self.ensure_tree_and_tiles_loaded(query.map_id, &tiles) {
            return true;
        }

        let trees = self.trees.lock().expect("vmap tree cache poisoned");
        let Some(Some(tree)) = trees.get(&query.map_id) else {
            return true;
        };
        tree.is_in_line_of_sight(
            Vec3::new(
                query.from.internal.x,
                query.from.internal.y,
                query.from.internal.z,
            ),
            Vec3::new(
                query.to.internal.x,
                query.to.internal.y,
                query.to.internal.z,
            ),
            ModelIgnoreFlags::Nothing,
        )
    }

    fn get_height(&self, map_id: u32, x: f32, y: f32, z: f32, max_search_dist: f32) -> f32 {
        if !self.enable_height || self.is_disabled_for(map_id, VMAP_DISABLE_HEIGHT) {
            return VMAP_INVALID_HEIGHT_VALUE;
        }

        let tile = Self::tile_index_for_world(x, y);
        if !self.ensure_tree_and_tiles_loaded(map_id, &[tile]) {
            return VMAP_INVALID_HEIGHT_VALUE;
        }

        let internal = VMapPosition { x, y, z }.to_internal_rep_like_cpp();
        let trees = self.trees.lock().expect("vmap tree cache poisoned");
        let Some(Some(tree)) = trees.get(&map_id) else {
            return VMAP_INVALID_HEIGHT_VALUE;
        };
        tree.get_height(
            Vec3::new(internal.x, internal.y, internal.z),
            max_search_dist,
        )
    }

    fn load_tile(&self, map_id: u32, gx: i32, gy: i32) {
        if !self.enable_los && !self.enable_height {
            return;
        }
        let _ = self.ensure_tree_and_tiles_loaded(map_id, &[(gx, gy)]);
    }

    /// Exact port of `VMapManager2::getAreaAndLiquidData` (`VMapManager2.cpp:287-316`),
    /// honoring `VMAP_DISABLE_LIQUIDSTATUS` and `VMAP_DISABLE_AREAFLAG`.
    /// Note: liquid type bitmask filtering (`reqLiquidType`) is applied in the
    /// `wow-world-core` caller where `LiquidType.db2` (`SoundBank`) is owned.
    fn get_area_and_liquid_data(
        &self,
        map_id: u32,
        x: f32,
        y: f32,
        z: f32,
    ) -> VMapAreaAndLiquidData {
        let disable_liquid = self.is_disabled_for(map_id, VMAP_DISABLE_LIQUIDSTATUS);
        let disable_area = self.is_disabled_for(map_id, VMAP_DISABLE_AREAFLAG);
        if disable_liquid && disable_area {
            return VMapAreaAndLiquidData::default();
        }

        let tile = Self::tile_index_for_world(x, y);
        if !self.ensure_tree_and_tiles_loaded(map_id, &[tile]) {
            return VMapAreaAndLiquidData::default();
        }

        let internal = VMapPosition { x, y, z }.to_internal_rep_like_cpp();
        let pos = Vec3::new(internal.x, internal.y, internal.z);
        let trees = self.trees.lock().expect("vmap tree cache poisoned");
        let Some(Some(tree)) = trees.get(&map_id) else {
            return VMapAreaAndLiquidData::default();
        };

        let mut data = VMapAreaAndLiquidData::default();
        if disable_liquid {
            if let Some((floor_z, area_info)) = tree.get_area_info(pos) {
                data.floor_z = floor_z;
                data.area_info = Some(area_info);
            }
            return data;
        }

        let mut info = LocationInfo::default();
        if tree.get_location_info(pos, &mut info) {
            data.floor_z = info.ground_z;
            if let (Some(hit_instance), Some(hit_model)) = (info.hit_instance, info.hit_model) {
                if let Some(level) = hit_instance.get_liquid_level(pos, hit_model) {
                    data.liquid_info = Some(VMapLiquidInfo {
                        liquid_type: hit_model.get_liquid_type(),
                        level,
                    });
                }
                if !disable_area {
                    data.area_info = Some(VMapAreaInfo {
                        adt_id: i32::from(hit_instance.adt_id),
                        root_id: info.root_id,
                        group_id: hit_model.group_wmo_id as i32,
                        mogp_flags: hit_model.mogp_flags,
                    });
                }
            }
        }
        data
    }

    fn is_in_dynamic_line_of_sight(
        &self,
        map_id: u32,
        instance_id: u32,
        from: Position,
        to: Position,
        phase_shift: &PhaseShift,
    ) -> bool {
        if !self.check_gobject_los {
            return true;
        }
        let trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        let Some(tree) = trees.get(&(map_id, instance_id)) else {
            return true;
        };
        tree.is_in_line_of_sight(
            Vec3::new(from.x, from.y, from.z),
            Vec3::new(to.x, to.y, to.z),
            phase_shift,
        )
    }

    fn get_dynamic_height(
        &self,
        map_id: u32,
        instance_id: u32,
        x: f32,
        y: f32,
        z: f32,
        max_search_dist: f32,
        phase_shift: &PhaseShift,
    ) -> f32 {
        let trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        let Some(tree) = trees.get(&(map_id, instance_id)) else {
            return VMAP_INVALID_HEIGHT_VALUE;
        };
        tree.get_height(x, y, z, max_search_dist, phase_shift)
    }

    fn get_dynamic_area_and_liquid_data(
        &self,
        map_id: u32,
        instance_id: u32,
        x: f32,
        y: f32,
        z: f32,
        phase_shift: &PhaseShift,
    ) -> VMapAreaAndLiquidData {
        let disable_area = self.is_disabled_for(map_id, VMAP_DISABLE_AREAFLAG);
        let disable_liquid = self.is_disabled_for(map_id, VMAP_DISABLE_LIQUIDSTATUS);
        if disable_area && disable_liquid {
            return VMapAreaAndLiquidData::default();
        }
        let trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        let Some(tree) = trees.get(&(map_id, instance_id)) else {
            return VMapAreaAndLiquidData::default();
        };
        tree.get_area_and_liquid_data(x, y, z, phase_shift, disable_area, disable_liquid)
    }

    fn get_dynamic_object_hit_pos(
        &self,
        map_id: u32,
        instance_id: u32,
        from: Position,
        to: Position,
        modify_dist: f32,
        phase_shift: &PhaseShift,
    ) -> (bool, Position) {
        let trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        let Some(tree) = trees.get(&(map_id, instance_id)) else {
            return (false, to);
        };
        let (hit, pos) = tree.get_object_hit_pos(
            Vec3::new(from.x, from.y, from.z),
            Vec3::new(to.x, to.y, to.z),
            modify_dist,
            phase_shift,
        );
        (hit, Position::new(pos.x, pos.y, pos.z, to.orientation))
    }

    fn sync_dynamic_gameobject(
        &self,
        map_id: u32,
        instance_id: u32,
        snapshot: &DynamicGameObjectSnapshotLikeCpp,
    ) -> bool {
        {
            let mut trees = self
                .dynamic_trees
                .lock()
                .expect("dynamic map tree cache poisoned");
            if let Some(tree) = trees.get_mut(&(map_id, instance_id))
                && tree.try_update_in_place(snapshot)
            {
                return true;
            }
        }

        let Some(list) = self.gameobject_model_list() else {
            return false;
        };
        let Some(model) =
            GameObjectModel::create(snapshot, list, |name, flags| self.acquire_model(name, flags))
        else {
            return false;
        };

        let mut trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        trees
            .entry((map_id, instance_id))
            .or_default()
            .insert_or_replace(model);
        true
    }

    fn remove_dynamic_gameobject(
        &self,
        map_id: u32,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> bool {
        let mut trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        trees
            .get_mut(&(map_id, instance_id))
            .is_some_and(|tree| tree.remove(guid))
    }

    fn retain_dynamic_gameobjects(
        &self,
        map_id: u32,
        instance_id: u32,
        live_guids: &HashSet<ObjectGuid>,
    ) -> usize {
        let mut trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        trees
            .get_mut(&(map_id, instance_id))
            .map_or(0, |tree| tree.retain_guids(live_guids))
    }

    fn update_dynamic_tree(&self, map_id: u32, instance_id: u32, diff_ms: u32) {
        let mut trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        if let Some(tree) = trees.get_mut(&(map_id, instance_id)) {
            tree.update(diff_ms);
        }
    }

    fn balance_dynamic_tree(&self, map_id: u32, instance_id: u32) {
        let mut trees = self
            .dynamic_trees
            .lock()
            .expect("dynamic map tree cache poisoned");
        if let Some(tree) = trees.get_mut(&(map_id, instance_id)) {
            tree.balance();
        }
    }
}
