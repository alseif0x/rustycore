//! Dynamic `GameObject` collision tree (`GameObjectModel` + `DynamicMapTree`).
//!
//! C++ 3.4.3 anchors:
//! - `src/common/Collision/Models/GameObjectModel.cpp` (`LoadGameObjectModelList`,
//!   `GameObjectModel::initialize`, `intersectRay`, `GetLocationInfo`, `GetLiquidLevel`)
//! - `src/common/Collision/DynamicTree.cpp` (`DynTreeImpl`, `DynamicMapTree::update`,
//!   `balance`, `getIntersectionTime`, `getObjectHitPos`, `isInLineOfSight`,
//!   `getHeight`, `getAreaInfo`, `getAreaAndLiquidData`)
//! - `src/server/game/Maps/Map.cpp` (`Map::isInLineOfSight`, `Map::GetGameObjectFloor`,
//!   `Map::GetFullTerrainStatusForPosition`)

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use wow_core::{ObjectGuid, Position};
use wow_entities::PhaseShift;

use super::location::{VMapAreaAndLiquidData, VMapAreaInfo, VMapLiquidInfo};
use super::math::{AaBox, Mat3, Ray, Vec3};
use super::model::{GroupModel, ModelIgnoreFlags, VMAP_MAGIC, WorldModel};
use crate::terrain::VMAP_INVALID_HEIGHT_VALUE;

/// C++ `CHECK_TREE_PERIOD` (`DynamicTree.cpp:19`): milliseconds between tree balance checks.
pub const CHECK_TREE_PERIOD_MS_LIKE_CPP: u32 = 200;

/// C++ `DynTreeImpl::update` threshold (`DynamicTree.cpp:113`): balance when `unbalanced_times >= 5`.
const UNBALANCED_BALANCE_THRESHOLD_LIKE_CPP: u32 = 5;

/// C++ `GameObjectModel.cpp:69` sanity cap on model name length inside `GameObjectModels.dtree`.
const MAX_MODEL_NAME_LEN_LIKE_CPP: usize = 500;

/// Metadata for one `GameObjectDisplayInfo` entry inside `vmaps/GameObjectModels.dtree`
/// (`GameObjectModel.cpp:36-47`).
#[derive(Debug, Clone, PartialEq)]
pub struct GameObjectModelData {
    pub bound: AaBox,
    pub name: String,
    pub is_wmo: bool,
}

/// Parsed `vmaps/GameObjectModels.dtree` table keyed by `displayId`
/// (`GameObjectModel.cpp:54-92`).
#[derive(Debug, Clone, Default)]
pub struct GameObjectModelList {
    entries: HashMap<u32, GameObjectModelData>,
}

impl GameObjectModelList {
    #[must_use]
    pub fn from_entries(entries: HashMap<u32, GameObjectModelData>) -> Self {
        Self { entries }
    }

    #[must_use]
    pub fn get(&self, display_id: u32) -> Option<&GameObjectModelData> {
        self.entries.get(&display_id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parse `GameObjectModels.dtree` bytes (`LoadGameObjectModelList`,
    /// `GameObjectModel.cpp:54-92`).
    pub fn load_from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < VMAP_MAGIC.len() || &bytes[..VMAP_MAGIC.len()] != VMAP_MAGIC {
            return Err("invalid GameObjectModels.dtree magic".to_owned());
        }

        let mut pos = VMAP_MAGIC.len();
        let mut entries = HashMap::new();

        while pos < bytes.len() {
            // Each entry begins with: u32 displayId + u8 isWmo + u32 name_length.
            if pos + 9 > bytes.len() {
                return Err(format!(
                    "truncated GameObjectModels.dtree header at byte {pos}"
                ));
            }
            let display_id = u32::from_le_bytes(
                bytes[pos..pos + 4]
                    .try_into()
                    .expect("4-byte display_id slice"),
            );
            pos += 4;

            let is_wmo = bytes[pos] != 0;
            pos += 1;

            let name_len = u32::from_le_bytes(
                bytes[pos..pos + 4]
                    .try_into()
                    .expect("4-byte name_len slice"),
            ) as usize;
            pos += 4;

            if name_len >= MAX_MODEL_NAME_LEN_LIKE_CPP {
                return Err(format!(
                    "GameObjectModels.dtree name length {name_len} >= {MAX_MODEL_NAME_LEN_LIKE_CPP}"
                ));
            }
            if pos + name_len + 24 > bytes.len() {
                return Err(format!(
                    "truncated GameObjectModels.dtree entry for displayId {display_id}"
                ));
            }

            let name = String::from_utf8_lossy(&bytes[pos..pos + name_len]).into_owned();
            pos += name_len;

            let v1 = read_vec3(&bytes[pos..pos + 12]);
            pos += 12;
            let v2 = read_vec3(&bytes[pos..pos + 12]);
            pos += 12;

            // C++ `GameObjectModel.cpp:80-86`: skip models with NaN bounds.
            if v1.x.is_nan()
                || v1.y.is_nan()
                || v1.z.is_nan()
                || v2.x.is_nan()
                || v2.y.is_nan()
                || v2.z.is_nan()
            {
                continue;
            }

            entries.insert(
                display_id,
                GameObjectModelData {
                    bound: AaBox::new(v1, v2),
                    name,
                    is_wmo,
                },
            );
        }

        Ok(Self { entries })
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
        Self::load_from_bytes(&bytes)
    }
}

fn read_vec3(slice: &[u8]) -> Vec3 {
    Vec3::new(
        f32::from_le_bytes(slice[0..4].try_into().expect("x f32")),
        f32::from_le_bytes(slice[4..8].try_into().expect("y f32")),
        f32::from_le_bytes(slice[8..12].try_into().expect("z f32")),
    )
}

/// Snapshot of canonical `GameObject` owner fields mirroring `GameObjectModelOwnerImpl`
/// (`GameObject.cpp:4363-4380`).
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicGameObjectSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub display_id: u32,
    pub name_set_id: u8,
    pub position: Position,
    pub rotation: [f32; 4],
    pub scale: f32,
    pub spawned: bool,
    pub collision_enabled: bool,
    pub phase_shift: PhaseShift,
}

/// Runtime collision model for one spawned `GameObject` in world coordinates
/// (`GameObjectModel`, `GameObjectModel.cpp:105-260`).
#[derive(Debug, Clone)]
pub struct GameObjectModel {
    guid: ObjectGuid,
    display_id: u32,
    name_set_id: u8,
    pos: Vec3,
    rotation: [f32; 4],
    inv_rot: Mat3,
    scale: f32,
    inv_scale: f32,
    bound: AaBox,
    is_wmo: bool,
    spawned: bool,
    collision_enabled: bool,
    phase_shift: PhaseShift,
    model: Arc<WorldModel>,
}

impl GameObjectModel {
    /// Construct a `GameObjectModel` from a canonical GO snapshot, the parsed
    /// `GameObjectModels.dtree` list, and a `.vmo` model loader (`GameObjectModel.cpp:105-149`).
    #[must_use]
    pub fn create(
        snapshot: &DynamicGameObjectSnapshotLikeCpp,
        model_list: &GameObjectModelList,
        acquire_model: impl FnOnce(&str, u32) -> Option<Arc<WorldModel>>,
    ) -> Option<Self> {
        let data = model_list.get(snapshot.display_id)?;
        if data.bound.is_zero() {
            return None;
        }
        let model = acquire_model(&data.name, 0)?;
        Some(Self::from_model_and_data(snapshot, data, model))
    }

    #[must_use]
    pub fn from_model_and_data(
        snapshot: &DynamicGameObjectSnapshotLikeCpp,
        data: &GameObjectModelData,
        model: Arc<WorldModel>,
    ) -> Self {
        let pos = Vec3::new(
            snapshot.position.x,
            snapshot.position.y,
            snapshot.position.z,
        );
        let scale = if snapshot.scale.is_finite() && snapshot.scale > 0.0 {
            snapshot.scale
        } else {
            1.0
        };
        let inv_scale = 1.0 / scale;
        let rot = Mat3::from_unit_quaternion_like_cpp(snapshot.rotation);
        let inv_rot = rot.transpose();

        // Exact `GameObjectModel::initialize` bounding box transform (`GameObjectModel.cpp:131-136`).
        let scaled_box = AaBox::new(data.bound.low * scale, data.bound.high * scale);
        let mut rotated_bounds = AaBox::empty();
        for corner in scaled_box.corners() {
            rotated_bounds.merge_point(rot.mul_vec(corner));
        }
        let bound = rotated_bounds.translate(pos);

        Self {
            guid: snapshot.guid,
            display_id: snapshot.display_id,
            name_set_id: snapshot.name_set_id,
            pos,
            rotation: snapshot.rotation,
            inv_rot,
            scale,
            inv_scale,
            bound,
            is_wmo: data.is_wmo,
            spawned: snapshot.spawned,
            collision_enabled: snapshot.collision_enabled,
            phase_shift: snapshot.phase_shift.clone(),
            model,
        }
    }

    #[must_use]
    pub const fn guid(&self) -> ObjectGuid {
        self.guid
    }

    #[must_use]
    pub const fn display_id(&self) -> u32 {
        self.display_id
    }

    #[must_use]
    pub const fn bound(&self) -> AaBox {
        self.bound
    }

    #[must_use]
    pub const fn is_map_object(&self) -> bool {
        self.is_wmo
    }

    #[must_use]
    pub const fn is_collision_enabled(&self) -> bool {
        self.collision_enabled
    }

    #[must_use]
    pub const fn is_spawned(&self) -> bool {
        self.spawned
    }

    /// True when display model and spatial transform are unchanged so only
    /// cheap dynamic flags (`spawned`, `collision_enabled`, `phase_shift`, `name_set_id`)
    /// need an in-place update without rebuilding bounds or re-acquiring the `.vmo`.
    #[must_use]
    pub fn matches_geometry_transform(&self, snapshot: &DynamicGameObjectSnapshotLikeCpp) -> bool {
        let scale = if snapshot.scale.is_finite() && snapshot.scale > 0.0 {
            snapshot.scale
        } else {
            1.0
        };
        self.display_id == snapshot.display_id
            && self.pos.x.to_bits() == snapshot.position.x.to_bits()
            && self.pos.y.to_bits() == snapshot.position.y.to_bits()
            && self.pos.z.to_bits() == snapshot.position.z.to_bits()
            && self.rotation[0].to_bits() == snapshot.rotation[0].to_bits()
            && self.rotation[1].to_bits() == snapshot.rotation[1].to_bits()
            && self.rotation[2].to_bits() == snapshot.rotation[2].to_bits()
            && self.rotation[3].to_bits() == snapshot.rotation[3].to_bits()
            && self.scale.to_bits() == scale.to_bits()
    }

    pub fn update_dynamic_state(&mut self, snapshot: &DynamicGameObjectSnapshotLikeCpp) {
        self.name_set_id = snapshot.name_set_id;
        self.spawned = snapshot.spawned;
        self.collision_enabled = snapshot.collision_enabled;
        if self.phase_shift != snapshot.phase_shift {
            self.phase_shift = snapshot.phase_shift.clone();
        }
    }

    /// Exact port of `GameObjectModel::intersectRay` (`GameObjectModel.cpp:163-186`).
    pub fn intersect_ray(
        &self,
        ray: &Ray,
        max_dist: &mut f32,
        stop_at_first_hit: bool,
        phase_shift: &PhaseShift,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        if !self.collision_enabled || !self.spawned || !self.phase_shift.can_see(phase_shift) {
            return false;
        }

        let time = ray.intersection_time_aabox(&self.bound);
        if !time.is_finite() || time >= *max_dist {
            return false;
        }

        let p = self.inv_rot.mul_vec(ray.origin - self.pos) * self.inv_scale;
        let mod_ray = Ray::new(p, self.inv_rot.mul_vec(ray.direction));
        let mut distance = *max_dist * self.inv_scale;
        let hit =
            self.model
                .intersect_ray(&mod_ray, &mut distance, stop_at_first_hit, ignore_flags);
        if hit {
            *max_dist = distance * self.scale;
        }
        hit
    }

    /// Exact port of `GameObjectModel::GetLocationInfo` (`GameObjectModel.cpp:215-244`).
    #[must_use]
    pub fn get_location_info(
        &self,
        point: Vec3,
        phase_shift: &PhaseShift,
    ) -> Option<(i32, &GroupModel, f32)> {
        if !self.collision_enabled
            || !self.spawned
            || !self.is_wmo
            || !self.phase_shift.can_see(phase_shift)
            || !self.bound.contains(point)
        {
            return None;
        }

        let p_model = self.inv_rot.mul_vec(point - self.pos) * self.inv_scale;
        let z_dir_model = self.inv_rot.mul_vec(Vec3::new(0.0, 0.0, -1.0));
        let (root_id, hit_model, z_dist) = self.model.get_location_info(p_model, z_dir_model)?;
        let model_ground = p_model + z_dir_model * z_dist;
        let world_z = (self.inv_rot.mul_row_vec(model_ground) * self.scale + self.pos).z;
        Some((root_id, hit_model, world_z))
    }

    /// Exact port of `GameObjectModel::GetLiquidLevel` (`GameObjectModel.cpp:246-260`).
    #[must_use]
    pub fn get_liquid_level(&self, point: Vec3, hit_model: &GroupModel) -> Option<f32> {
        let p_model = self.inv_rot.mul_vec(point - self.pos) * self.inv_scale;
        let z_dist = hit_model.get_liquid_level(p_model)?;
        Some(z_dist * self.scale + self.pos.z)
    }
}

#[derive(Debug, Clone)]
enum BvhNode {
    Leaf {
        bound: AaBox,
        start: usize,
        end: usize,
    },
    Internal {
        bound: AaBox,
        left: usize,
        right: usize,
    },
}

/// Per-map/instance dynamic `GameObject` spatial tree mirroring C++ `DynamicMapTree`
/// (`DynamicTree.cpp:1-303`).
#[derive(Debug, Default)]
pub struct DynamicMapTree {
    entries: Vec<GameObjectModel>,
    index_by_guid: HashMap<ObjectGuid, usize>,
    bvh_nodes: Vec<BvhNode>,
    bvh_order: Vec<usize>,
    bvh_valid: bool,
    unbalanced_times: u32,
    update_timer_ms: u32,
}

impl DynamicMapTree {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn contains(&self, guid: ObjectGuid) -> bool {
        self.index_by_guid.contains_key(&guid)
    }

    #[must_use]
    pub const fn unbalanced_times(&self) -> u32 {
        self.unbalanced_times
    }

    /// Fast-path in-place update if `guid` already exists with identical geometry transform.
    /// Returns `true` if handled in-place (no `.vmo` lookup or rebalance needed).
    pub fn try_update_in_place(&mut self, snapshot: &DynamicGameObjectSnapshotLikeCpp) -> bool {
        let Some(&idx) = self.index_by_guid.get(&snapshot.guid) else {
            return false;
        };
        let entry = &mut self.entries[idx];
        if !entry.matches_geometry_transform(snapshot) {
            return false;
        }
        entry.update_dynamic_state(snapshot);
        true
    }

    /// Insert a new model or replace an existing model for the same `ObjectGuid`.
    pub fn insert_or_replace(&mut self, model: GameObjectModel) {
        let guid = model.guid();
        if let Some(&idx) = self.index_by_guid.get(&guid) {
            self.entries[idx] = model;
        } else {
            let idx = self.entries.len();
            self.entries.push(model);
            self.index_by_guid.insert(guid, idx);
        }
        self.bvh_valid = false;
        self.unbalanced_times = self.unbalanced_times.saturating_add(1);
    }

    /// Remove a `GameObjectModel` by `ObjectGuid` (`DynamicMapTree::remove`).
    pub fn remove(&mut self, guid: ObjectGuid) -> bool {
        let Some(idx) = self.index_by_guid.remove(&guid) else {
            return false;
        };
        self.entries.swap_remove(idx);
        if let Some(moved) = self.entries.get(idx) {
            self.index_by_guid.insert(moved.guid(), idx);
        }
        self.bvh_valid = false;
        self.unbalanced_times = self.unbalanced_times.saturating_add(1);
        true
    }

    /// Prune any entries not present in `live_guids`, returning the count removed.
    pub fn retain_guids(&mut self, live_guids: &HashSet<ObjectGuid>) -> usize {
        let stale: Vec<ObjectGuid> = self
            .index_by_guid
            .keys()
            .copied()
            .filter(|guid| !live_guids.contains(guid))
            .collect();
        let removed = stale.len();
        for guid in stale {
            let _ = self.remove(guid);
        }
        removed
    }

    /// Exact port of `DynTreeImpl::update` (`DynamicTree.cpp:104-119`):
    /// checks every `CHECK_TREE_PERIOD` (`200ms`) and rebalances when `unbalanced_times >= 5`.
    pub fn update(&mut self, diff_ms: u32) {
        self.update_timer_ms = self.update_timer_ms.saturating_add(diff_ms);
        if self.update_timer_ms < CHECK_TREE_PERIOD_MS_LIKE_CPP {
            return;
        }
        self.update_timer_ms %= CHECK_TREE_PERIOD_MS_LIKE_CPP;
        if self.unbalanced_times >= UNBALANCED_BALANCE_THRESHOLD_LIKE_CPP {
            self.balance();
        }
    }

    /// Rebuild the spatial BVH acceleration structure and reset `unbalanced_times`
    /// (`DynamicMapTree::balance`, `DynamicTree.cpp:98-102`).
    pub fn balance(&mut self) {
        self.bvh_nodes.clear();
        self.bvh_order.clear();
        if !self.entries.is_empty() {
            self.bvh_order.extend(0..self.entries.len());
            let total = self.bvh_order.len();
            self.build_bvh_node(0, total);
        }
        self.bvh_valid = true;
        self.unbalanced_times = 0;
    }

    fn build_bvh_node(&mut self, start: usize, end: usize) -> usize {
        let mut bound = AaBox::empty();
        for &entry_idx in &self.bvh_order[start..end] {
            bound.merge_box(&self.entries[entry_idx].bound);
        }
        let count = end - start;
        if count <= 4 {
            let node_idx = self.bvh_nodes.len();
            self.bvh_nodes.push(BvhNode::Leaf { bound, start, end });
            return node_idx;
        }

        let extent = bound.high - bound.low;
        let axis = if extent.x >= extent.y && extent.x >= extent.z {
            0usize
        } else if extent.y >= extent.z {
            1usize
        } else {
            2usize
        };
        let entries = &self.entries;
        self.bvh_order[start..end].sort_by(|&a, &b| {
            let ca = entries[a].bound.center()[axis];
            let cb = entries[b].bound.center()[axis];
            ca.total_cmp(&cb)
        });
        let mid = start + count / 2;
        let node_idx = self.bvh_nodes.len();
        self.bvh_nodes.push(BvhNode::Leaf { bound, start, end });
        let left = self.build_bvh_node(start, mid);
        let right = self.build_bvh_node(mid, end);
        self.bvh_nodes[node_idx] = BvhNode::Internal { bound, left, right };
        node_idx
    }

    fn traverse_ray(
        &self,
        ray: &Ray,
        max_dist: &mut f32,
        stop_at_first_hit: bool,
        phase_shift: &PhaseShift,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        if !self.bvh_valid || self.bvh_nodes.is_empty() {
            let mut hit = false;
            for model in &self.entries {
                if model.intersect_ray(ray, max_dist, stop_at_first_hit, phase_shift, ignore_flags)
                {
                    hit = true;
                    if stop_at_first_hit {
                        return true;
                    }
                }
            }
            return hit;
        }

        let mut hit = false;
        let mut stack = [0usize; 64];
        let mut top = 1usize;
        while top > 0 {
            top -= 1;
            let node_idx = stack[top];
            match self.bvh_nodes[node_idx] {
                BvhNode::Leaf { bound, start, end } => {
                    let t = ray.intersection_time_aabox(&bound);
                    if !t.is_finite() || t >= *max_dist {
                        continue;
                    }
                    for &entry_idx in &self.bvh_order[start..end] {
                        if self.entries[entry_idx].intersect_ray(
                            ray,
                            max_dist,
                            stop_at_first_hit,
                            phase_shift,
                            ignore_flags,
                        ) {
                            hit = true;
                            if stop_at_first_hit {
                                return true;
                            }
                        }
                    }
                }
                BvhNode::Internal { bound, left, right } => {
                    let t = ray.intersection_time_aabox(&bound);
                    if !t.is_finite() || t >= *max_dist {
                        continue;
                    }
                    if top + 2 <= stack.len() {
                        stack[top] = right;
                        stack[top + 1] = left;
                        top += 2;
                    }
                }
            }
        }
        hit
    }

    fn traverse_point<'a>(&'a self, point: Vec3, mut visitor: impl FnMut(&'a GameObjectModel)) {
        if self.entries.is_empty() {
            return;
        }
        if !self.bvh_valid || self.bvh_nodes.is_empty() {
            for model in &self.entries {
                if model.bound.contains(point) {
                    visitor(model);
                }
            }
            return;
        }

        let mut stack = [0usize; 64];
        let mut top = 1usize;
        while top > 0 {
            top -= 1;
            match self.bvh_nodes[stack[top]] {
                BvhNode::Leaf { bound, start, end } => {
                    if !bound.contains(point) {
                        continue;
                    }
                    for &entry_idx in &self.bvh_order[start..end] {
                        let model = &self.entries[entry_idx];
                        if model.bound.contains(point) {
                            visitor(model);
                        }
                    }
                }
                BvhNode::Internal { bound, left, right } => {
                    if !bound.contains(point) {
                        continue;
                    }
                    if top + 2 <= stack.len() {
                        stack[top] = right;
                        stack[top + 1] = left;
                        top += 2;
                    }
                }
            }
        }
    }

    /// Exact port of `DynamicMapTree::getIntersectionTime` (`DynamicTree.cpp:166-177`).
    pub fn get_intersection_time(
        &self,
        ray: &Ray,
        end_pos: Vec3,
        max_dist: &mut f32,
        phase_shift: &PhaseShift,
    ) -> bool {
        let mut distance = *max_dist;
        if self.traverse_ray(
            ray,
            &mut distance,
            false,
            phase_shift,
            ModelIgnoreFlags::Nothing,
        ) {
            *max_dist = distance;
            true
        } else {
            let _ = end_pos;
            false
        }
    }

    /// Exact port of `DynamicMapTree::getObjectHitPos` (`DynamicTree.cpp:179-215`).
    #[must_use]
    pub fn get_object_hit_pos(
        &self,
        start_pos: Vec3,
        end_pos: Vec3,
        modify_dist: f32,
        phase_shift: &PhaseShift,
    ) -> (bool, Vec3) {
        let diff = end_pos - start_pos;
        let max_dist = diff.magnitude();
        if !max_dist.is_finite() || max_dist < 1e-10 {
            return (false, end_pos);
        }
        let dir = diff * (1.0 / max_dist);
        let ray = Ray::new(start_pos, dir);
        let mut dist = max_dist;
        if self.get_intersection_time(&ray, end_pos, &mut dist, phase_shift) {
            let mut hit_pos = start_pos + dir * dist;
            if modify_dist < 0.0 {
                if (hit_pos - start_pos).magnitude() > -modify_dist {
                    hit_pos = hit_pos + dir * modify_dist;
                } else {
                    hit_pos = start_pos;
                }
            } else {
                hit_pos = hit_pos + dir * modify_dist;
            }
            (true, hit_pos)
        } else {
            (false, end_pos)
        }
    }

    /// Exact port of `DynamicMapTree::isInLineOfSight` (`DynamicTree.cpp:217-230`).
    #[must_use]
    pub fn is_in_line_of_sight(
        &self,
        start_pos: Vec3,
        end_pos: Vec3,
        phase_shift: &PhaseShift,
    ) -> bool {
        let diff = end_pos - start_pos;
        let mut max_dist = diff.magnitude();
        if !max_dist.is_finite() || max_dist < 1e-10 {
            return true;
        }
        let dir = diff * (1.0 / max_dist);
        let ray = Ray::new(start_pos, dir);
        !self.traverse_ray(
            &ray,
            &mut max_dist,
            true,
            phase_shift,
            ModelIgnoreFlags::Nothing,
        )
    }

    /// Exact port of `DynamicMapTree::getHeight` (`DynamicTree.cpp:232-243`).
    #[must_use]
    pub fn get_height(
        &self,
        x: f32,
        y: f32,
        z: f32,
        max_search_dist: f32,
        phase_shift: &PhaseShift,
    ) -> f32 {
        let origin = Vec3::new(x, y, z);
        let ray = Ray::new(origin, Vec3::new(0.0, 0.0, -1.0));
        let mut dist = max_search_dist;
        if self.traverse_ray(
            &ray,
            &mut dist,
            false,
            phase_shift,
            ModelIgnoreFlags::Nothing,
        ) {
            z - dist
        } else {
            VMAP_INVALID_HEIGHT_VALUE
        }
    }

    /// Exact port of `DynamicMapTree::getAreaAndLiquidData` (`DynamicTree.cpp:263-303`).
    #[must_use]
    pub fn get_area_and_liquid_data(
        &self,
        x: f32,
        y: f32,
        z: f32,
        phase_shift: &PhaseShift,
        disable_area: bool,
        disable_liquid: bool,
    ) -> VMapAreaAndLiquidData {
        if disable_area && disable_liquid {
            return VMapAreaAndLiquidData::default();
        }
        // C++ `DynamicTree.cpp:265`: probe at `(x, y, z + 0.5f)`.
        let probe = Vec3::new(x, y, z + 0.5);
        let mut best: Option<(&GameObjectModel, i32, &GroupModel, f32)> = None;
        self.traverse_point(probe, |model| {
            if let Some((root_id, hit_model, world_z)) = model.get_location_info(probe, phase_shift)
            {
                let replace = best.is_none_or(|(_, _, _, best_z)| world_z > best_z);
                if replace {
                    best = Some((model, root_id, hit_model, world_z));
                }
            }
        });

        let mut data = VMapAreaAndLiquidData::default();
        if let Some((hit_go, root_id, hit_model, world_z)) = best {
            data.floor_z = world_z;
            if !disable_liquid && let Some(level) = hit_go.get_liquid_level(probe, hit_model) {
                data.liquid_info = Some(VMapLiquidInfo {
                    liquid_type: hit_model.get_liquid_type(),
                    level,
                });
            }
            if !disable_area {
                data.area_info = Some(VMapAreaInfo {
                    adt_id: i32::from(hit_go.name_set_id),
                    root_id,
                    group_id: hit_model.group_wmo_id as i32,
                    mogp_flags: hit_model.mogp_flags,
                });
            }
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn build_synthetic_dtree(entries: &[(u32, bool, &str, Vec3, Vec3)]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(VMAP_MAGIC);
        for &(display_id, is_wmo, name, v1, v2) in entries {
            buf.extend_from_slice(&display_id.to_le_bytes());
            buf.push(u8::from(is_wmo));
            buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
            buf.extend_from_slice(name.as_bytes());
            for v in [v1, v2] {
                buf.extend_from_slice(&v.x.to_le_bytes());
                buf.extend_from_slice(&v.y.to_le_bytes());
                buf.extend_from_slice(&v.z.to_le_bytes());
            }
        }
        buf
    }

    #[test]
    fn gameobject_model_list_parses_entries_and_skips_nan_bounds() {
        let bytes = build_synthetic_dtree(&[
            (
                101,
                false,
                "door_model",
                Vec3::new(-1.0, -2.0, 0.0),
                Vec3::new(1.0, 2.0, 5.0),
            ),
            (
                102,
                true,
                "wmo_platform",
                Vec3::new(-10.0, -10.0, 0.0),
                Vec3::new(10.0, 10.0, 4.0),
            ),
            (
                103,
                false,
                "broken_nan",
                Vec3::new(f32::NAN, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 1.0),
            ),
        ]);

        let list = GameObjectModelList::load_from_bytes(&bytes).expect("parse dtree");
        assert_eq!(list.len(), 2);
        let door = list.get(101).expect("door entry");
        assert!(!door.is_wmo);
        assert_eq!(door.name, "door_model");
        assert_eq!(door.bound.high.z, 5.0);
        let wmo = list.get(102).expect("wmo entry");
        assert!(wmo.is_wmo);
        assert!(list.get(103).is_none(), "NaN bounds entry must be skipped");
    }

    #[test]
    fn real_gameobject_models_dtree_parses_when_present_on_host() {
        let path =
            PathBuf::from("/home/server/woltk-server-core/Data/vmaps/GameObjectModels.dtree");
        if !path.exists() {
            return;
        }
        let list = GameObjectModelList::load_from_file(&path).expect("parse real dtree");
        assert!(
            list.len() > 1000,
            "expected >1000 GameObjectModels.dtree entries, got {}",
            list.len()
        );
        let first = list.get(1).expect("displayId 1 exists in real dtree");
        assert!(!first.name.is_empty());
        assert!(!first.bound.is_zero());
    }

    #[test]
    fn quaternion_rotation_matrix_rotates_90_degrees_around_z() {
        let half = std::f32::consts::FRAC_PI_4;
        let q = [0.0, 0.0, half.sin(), half.cos()];
        let rot = Mat3::from_unit_quaternion_like_cpp(q);
        let v = rot.mul_vec(Vec3::new(1.0, 0.0, 0.0));
        assert!(v.x.abs() < 1e-5, "expected x ~ 0, got {}", v.x);
        assert!((v.y - 1.0).abs() < 1e-5, "expected y ~ 1, got {}", v.y);
        assert!(v.z.abs() < 1e-5, "expected z ~ 0, got {}", v.z);
    }
}
