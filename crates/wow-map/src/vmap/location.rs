//! Static VMap WMO area, location, and liquid-height queries.
//!
//! C++ 3.4.3 anchors:
//! - `common/Collision/VMapDefinitions.h` (`LIQUID_TILE_SIZE`)
//! - `common/Collision/Models/WorldModel.cpp` (`WmoLiquid::GetLiquidHeight`,
//!   `GroupModel::IsInsideObject`, `GroupModel::GetLiquidLevel`,
//!   `GroupModel::GetLiquidType`, `WorldModel::IntersectPoint`,
//!   `WorldModel::GetLocationInfo`)
//! - `common/Collision/Models/ModelInstance.cpp` (`ModelInstance::intersectPoint`,
//!   `ModelInstance::GetLocationInfo`, `ModelInstance::GetLiquidLevel`)
//! - `common/Collision/Maps/MapTree.cpp` (`StaticMapTree::getAreaInfo`,
//!   `StaticMapTree::GetLocationInfo`)

use super::manager::StaticMapTree;
use super::math::{Ray, Vec3};
use super::model::{GroupModel, MOD_M2, ModelInstance, WmoLiquid, WorldModel};
use crate::terrain::VMAP_INVALID_HEIGHT_VALUE;

/// C++ `VMAP::LIQUID_TILE_SIZE` (`VMapDefinitions.h:23`).
pub const LIQUID_TILE_SIZE: f32 = 533.333_f32 / 128.0_f32;

/// C++ `VMAP::AreaAndLiquidData::AreaInfo` (`IVMapManager.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VMapAreaInfo {
    pub adt_id: i32,
    pub root_id: i32,
    pub group_id: i32,
    pub mogp_flags: u32,
}

/// C++ `VMAP::AreaAndLiquidData::LiquidInfo` (`IVMapManager.h`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VMapLiquidInfo {
    pub liquid_type: u32,
    pub level: f32,
}

/// C++ `VMAP::AreaAndLiquidData` (`IVMapManager.h`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VMapAreaAndLiquidData {
    pub floor_z: f32,
    pub area_info: Option<VMapAreaInfo>,
    pub liquid_info: Option<VMapLiquidInfo>,
}

impl Default for VMapAreaAndLiquidData {
    fn default() -> Self {
        Self {
            floor_z: VMAP_INVALID_HEIGHT_VALUE,
            area_info: None,
            liquid_info: None,
        }
    }
}

/// C++ `VMAP::LocationInfo` (`MapTree.h:39-46`).
#[derive(Debug, Clone, Copy)]
pub struct LocationInfo<'a> {
    pub root_id: i32,
    pub hit_instance: Option<&'a ModelInstance>,
    pub hit_model: Option<&'a GroupModel>,
    pub ground_z: f32,
}

impl Default for LocationInfo<'_> {
    fn default() -> Self {
        Self {
            root_id: -1,
            hit_instance: None,
            hit_model: None,
            ground_z: f32::NEG_INFINITY,
        }
    }
}

impl WmoLiquid {
    /// C++ `WmoLiquid::GetType` (`WorldModel.h:61`).
    #[must_use]
    pub const fn liquid_type(&self) -> u32 {
        self.liquid_type
    }

    /// Exact port of `WmoLiquid::GetLiquidHeight` (`WorldModel.cpp:157-211`).
    #[must_use]
    pub fn get_liquid_height(&self, pos: Vec3) -> Option<f32> {
        let Some(flags) = self.flags.as_deref() else {
            return self.heights.first().copied();
        };

        let tx_f = (pos.x - self.corner.x) / LIQUID_TILE_SIZE;
        if !tx_f.is_finite() || tx_f < 0.0 {
            return None;
        }
        let tx = tx_f as u32;
        if tx >= self.tiles_x {
            return None;
        }

        let ty_f = (pos.y - self.corner.y) / LIQUID_TILE_SIZE;
        if !ty_f.is_finite() || ty_f < 0.0 {
            return None;
        }
        let ty = ty_f as u32;
        if ty >= self.tiles_y {
            return None;
        }

        // Disabled liquid tiles always have low nibble `0x0F` (`WorldModel.cpp:177`).
        let flag_idx =
            (tx as usize).checked_add((ty as usize).checked_mul(self.tiles_x as usize)?)?;
        if (flags.get(flag_idx).copied()? & 0x0F) == 0x0F {
            return None;
        }

        let dx = tx_f - (tx as f32);
        let dy = ty_f - (ty as f32);
        let row_offset = (self.tiles_x as usize).checked_add(1)?;
        let txu = tx as usize;
        let tyu = ty as usize;
        let h00 = *self.heights.get(txu + tyu * row_offset)?;
        let h11 = *self.heights.get((txu + 1) + (tyu + 1) * row_offset)?;

        let liq_height = if dx > dy {
            // Case (a): lower-right triangle `(0,0) -> (1,0) -> (1,1)`.
            let h10 = *self.heights.get((txu + 1) + tyu * row_offset)?;
            let sx = h10 - h00;
            let sy = h11 - h10;
            h00 + dx * sx + dy * sy
        } else {
            // Case (b): upper-left triangle `(0,0) -> (0,1) -> (1,1)`.
            let h01 = *self.heights.get(txu + (tyu + 1) * row_offset)?;
            let sx = h11 - h01;
            let sy = h01 - h00;
            h00 + dx * sx + dy * sy
        };
        Some(liq_height)
    }
}

impl GroupModel {
    /// Exact port of `GroupModel::IsInsideObject` (`WorldModel.cpp:419-430`).
    #[must_use]
    pub fn is_inside_object(&self, pos: Vec3, down: Vec3) -> Option<f32> {
        if self.triangles.is_empty() || !self.bound.contains(pos) {
            return None;
        }
        let r_pos = pos - down * 0.1;
        let mut dist = f32::INFINITY;
        let ray = Ray::new(r_pos, down);
        if self.intersect_ray(&ray, &mut dist, false) {
            Some(dist - 0.1)
        } else {
            None
        }
    }

    /// Exact port of `GroupModel::GetLiquidLevel` (`WorldModel.cpp:432-437`).
    #[must_use]
    pub fn get_liquid_level(&self, pos: Vec3) -> Option<f32> {
        self.liquid
            .as_ref()
            .and_then(|liq| liq.get_liquid_height(pos))
    }

    /// Exact port of `GroupModel::GetLiquidType` (`WorldModel.cpp:439-444`).
    #[must_use]
    pub fn get_liquid_type(&self) -> u32 {
        self.liquid.as_ref().map_or(0, WmoLiquid::liquid_type)
    }
}

impl WorldModel {
    /// Exact port of `WorldModel::GetLocationInfo` (`WorldModel.cpp:495-566`).
    #[must_use]
    pub fn get_location_info(&self, p: Vec3, down: Vec3) -> Option<(i32, &GroupModel, f32)> {
        if self.group_models.is_empty() {
            return None;
        }

        let mut best_dist = f32::INFINITY;
        let mut best_idx: Option<usize> = None;

        self.group_tree.intersect_point(p, |point, entry| {
            let idx = entry as usize;
            if let Some(gm) = self.group_models.get(idx)
                && let Some(group_z) = gm.is_inside_object(point, down)
                && group_z < best_dist
            {
                best_dist = group_z;
                best_idx = Some(idx);
            }
        });

        best_idx.map(|idx| (self.root_wmo_id as i32, &self.group_models[idx], best_dist))
    }
}

impl ModelInstance {
    /// Exact port of `ModelInstance::GetLocationInfo` (`ModelInstance.cpp:100-138`).
    pub fn get_location_info<'a>(&'a self, p: Vec3, info: &mut LocationInfo<'a>) -> bool {
        let Some(model) = self.model.as_deref() else {
            return false;
        };

        // M2 files do not carry WMO area/liquid info (`ModelInstance.cpp:111`).
        if (self.flags & MOD_M2) != 0 {
            return false;
        }
        if !self.bound.contains(p) {
            return false;
        }

        let p_model = self.inv_rot.mul_vec(p - self.pos) * self.inv_scale;
        let z_dir_model = self.inv_rot.mul_vec(Vec3::new(0.0, 0.0, -1.0));

        if let Some((root_id, hit_model, z_dist)) = model.get_location_info(p_model, z_dir_model) {
            let model_ground = p_model + z_dir_model * z_dist;
            let world_z = (self.inv_rot.mul_row_vec(model_ground) * self.scale + self.pos).z;
            if info.ground_z < world_z {
                info.root_id = root_id;
                info.hit_model = Some(hit_model);
                info.ground_z = world_z;
                info.hit_instance = Some(self);
                return true;
            }
        }
        false
    }

    /// Exact port of `ModelInstance::GetLiquidLevel` (`ModelInstance.cpp:140-154`).
    #[must_use]
    pub fn get_liquid_level(&self, p: Vec3, hit_model: &GroupModel) -> Option<f32> {
        let p_model = self.inv_rot.mul_vec(p - self.pos) * self.inv_scale;
        let z_dist = hit_model.get_liquid_level(p_model)?;
        Some(z_dist * self.scale + self.pos.z)
    }
}

impl StaticMapTree {
    /// Exact port of `StaticMapTree::GetLocationInfo` (`MapTree.cpp:69-85, 115-120`).
    pub fn get_location_info<'a>(&'a self, pos: Vec3, info: &mut LocationInfo<'a>) -> bool {
        let mut result = false;
        self.tree.intersect_point(pos, |point, entry| {
            if let Some(inst) = self.tree_values.get(entry as usize)
                && inst.get_location_info(point, info)
            {
                result = true;
            }
        });
        result
    }

    /// Exact port of `StaticMapTree::getAreaInfo` (`MapTree.cpp:99-113`) via `GetLocationInfo`.
    #[must_use]
    pub fn get_area_info(&self, pos: Vec3) -> Option<(f32, VMapAreaInfo)> {
        let mut info = LocationInfo::default();
        if !self.get_location_info(pos, &mut info) {
            return None;
        }
        let hit_instance = info.hit_instance?;
        let hit_model = info.hit_model?;
        Some((
            info.ground_z,
            VMapAreaInfo {
                adt_id: i32::from(hit_instance.adt_id),
                root_id: info.root_id,
                group_id: hit_model.group_wmo_id as i32,
                mogp_flags: hit_model.mogp_flags,
            },
        ))
    }
}
