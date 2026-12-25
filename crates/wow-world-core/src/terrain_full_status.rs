//! C++ `TerrainInfo::GetFullTerrainStatusForPosition` (`TerrainMgr.cpp:320-472`).
//!
//! Combines static VMap WMO area/floor/liquid queries (`VMapManager2::getAreaAndLiquidData`),
//! `WMOAreaTable.db2` lookup (with `WmoGroupID = -1` fallback), `.map` grid height/area/liquid
//! data, `AreaFlags::{ForceIndoors, ForceOutdoors}`, `IsInWMOInterior(mogpFlags & 0x2000)`
//! grid-liquid suppression, and `AreaTableEntry::LiquidTypeID[4]` / Outland map `530` overrides.

use wow_entities::{
    INVALID_HEIGHT, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP, LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP,
    LIQUID_HEADER_TYPE_SLIME_LIKE_CPP, LIQUID_HEADER_TYPE_WATER_LIKE_CPP, LiquidDataLikeCpp,
    PhaseShift, Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP, Z_LIQUID_STATUS_IN_WATER_LIKE_CPP,
    Z_LIQUID_STATUS_NO_WATER_LIKE_CPP, Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP,
    Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP, Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP,
};
use wow_map::{VMAP_INVALID_HEIGHT_VALUE, VMapAreaInfo};

use crate::terrain::LiveTerrainHeights;

/// C++ `GROUND_HEIGHT_TOLERANCE` (`SharedDefines.h`).
const GROUND_HEIGHT_TOLERANCE_LIKE_CPP: f32 = 0.05;
/// C++ `G3D::fuzzyEps` (`g3dmath.h`).
const G3D_FUZZY_EPSILON_LIKE_CPP: f32 = 1e-5;
/// C++ WMO `MOGP` outdoor flag bit (`TerrainMgr.cpp:380`).
pub const WMO_MOGP_FLAG_OUTDOORS_LIKE_CPP: u32 = 0x0000_0008;
/// C++ WMO `MOGP` interior flag bit (`TerrainMgr.cpp:322`).
pub const WMO_MOGP_FLAG_INTERIOR_LIKE_CPP: u32 = 0x0000_2000;
/// C++ `WMOAreaTableEntry::Flags` force-indoors bit (`TerrainMgr.cpp:386`).
pub const WMO_AREA_FLAG_FORCE_INDOORS_LIKE_CPP: u8 = 0x02;
/// C++ `WMOAreaTableEntry::Flags` force-outdoors bit (`TerrainMgr.cpp:384`).
pub const WMO_AREA_FLAG_FORCE_OUTDOORS_LIKE_CPP: u8 = 0x04;

/// Exact port of C++ `IsInWMOInterior` (`TerrainMgr.cpp:320-323`).
#[must_use]
pub const fn is_in_wmo_interior_like_cpp(mogp_flags: u32) -> bool {
    (mogp_flags & WMO_MOGP_FLAG_INTERIOR_LIKE_CPP) != 0
}

#[inline]
fn fuzzy_ge_like_cpp(a: f32, b: f32) -> bool {
    a >= b - G3D_FUZZY_EPSILON_LIKE_CPP
}

#[inline]
fn fuzzy_lt_like_cpp(a: f32, b: f32) -> bool {
    a < b - G3D_FUZZY_EPSILON_LIKE_CPP
}

/// C++ `GetLiquidFlags` (`World.cpp` / `VMapManager2.cpp:308`):
/// maps a `LiquidType.db2` entry ID to its `map_liquidHeaderTypeFlags` bit (`1 << SoundBank`).
#[must_use]
fn vmap_liquid_flags_like_cpp(
    liquid_type: u32,
    liquid_types: Option<&wow_data::LiquidTypeStore>,
) -> u8 {
    if let Some(store) = liquid_types {
        return store.get(liquid_type).map_or(0, |entry| {
            let bank = usize::from(entry.sound_bank);
            if bank < 8 { 1_u8 << bank } else { 0 }
        });
    }
    // Minimal fallback when `LiquidType.db2` is not loaded (e.g. synthetic unit tests).
    match liquid_type {
        0 => 0,
        1 | 5 | 9 | 13 => LIQUID_HEADER_TYPE_WATER_LIKE_CPP,
        2 | 6 | 10 | 14 => LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP,
        3 | 7 | 11 | 15 => LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP,
        4 | 8 | 12 | 16 => LIQUID_HEADER_TYPE_SLIME_LIKE_CPP,
        _ => LIQUID_HEADER_TYPE_WATER_LIKE_CPP,
    }
}

#[must_use]
fn liquid_sound_bank_like_cpp(
    liquid_type: u32,
    liquid_types: Option<&wow_data::LiquidTypeStore>,
) -> usize {
    if let Some(store) = liquid_types {
        return store
            .get(liquid_type)
            .map_or(0, |entry| usize::from(entry.sound_bank));
    }
    match liquid_type {
        2 | 6 | 10 | 14 => 1,
        3 | 7 | 11 | 15 => 2,
        4 | 8 | 12 | 16 => 3,
        _ => 0,
    }
}

/// C++ `PositionFullTerrainStatus` (`TerrainMgr.h` / `TerrainMgr.cpp:325-472`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FullTerrainStatusLikeCpp {
    pub area_id: u32,
    pub zone_id: u32,
    pub floor_z: f32,
    pub outdoors: bool,
    pub liquid_status: u32,
    pub liquid_data: Option<LiquidDataLikeCpp>,
    pub wmo_area_info: Option<VMapAreaInfo>,
    /// True when either static VMap WMO geometry or a `.map` grid tile produced a non-zero area ID.
    pub has_terrain_area_authority: bool,
}

impl LiveTerrainHeights {
    /// Exact port of `TerrainInfo::GetFullTerrainStatusForPosition` (`TerrainMgr.cpp:325-472`)
    /// for instance `0` and the default `PhaseShift`.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn full_terrain_status_like_cpp(
        &self,
        map_id: u32,
        x: f32,
        y: f32,
        z: f32,
        req_liquid_type: u8,
        collision_height: f32,
        area_table: Option<&wow_data::AreaTableStore>,
        liquid_types: Option<&wow_data::LiquidTypeStore>,
        map_area_id_fallback: impl FnOnce(u32) -> u32,
    ) -> FullTerrainStatusLikeCpp {
        self.full_terrain_status_for_phase_like_cpp(
            map_id,
            0,
            &PhaseShift::default(),
            x,
            y,
            z,
            req_liquid_type,
            collision_height,
            area_table,
            liquid_types,
            map_area_id_fallback,
        )
    }

    /// Exact port of `TerrainInfo::GetFullTerrainStatusForPosition` (`TerrainMgr.cpp:325-472`)
    /// combining static VMap WMO data, dynamic `GameObjectModel` WMO data (`_dynamicTree`),
    /// `WMOAreaTable.db2`, `.map` grid height/area/liquid, `AreaTable.db2`
    /// (`ForceIndoors`/`ForceOutdoors`/`LiquidTypeID[4]`), and `LiquidType.db2`.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn full_terrain_status_for_phase_like_cpp(
        &self,
        map_id: u32,
        instance_id: u32,
        phase_shift: &PhaseShift,
        x: f32,
        y: f32,
        z: f32,
        req_liquid_type: u8,
        collision_height: f32,
        area_table: Option<&wow_data::AreaTableStore>,
        liquid_types: Option<&wow_data::LiquidTypeStore>,
        map_area_id_fallback: impl FnOnce(u32) -> u32,
    ) -> FullTerrainStatusLikeCpp {
        let terrain = self.terrain_for_map(map_id);
        let vmap_data = terrain.vmap_area_and_liquid_data(x, y, z);
        let dyn_data = terrain.vmap_dynamic_area_and_liquid_data(instance_id, x, y, z, phase_shift);
        let grid_area_id = u32::from(terrain.grid_area(x, y));
        let grid_map_height = terrain.grid_height(x, y);

        let mut use_grid_liquid = true;

        // Floor selection (`TerrainMgr.cpp:347-368`): closest floor beneath `z + 0.05`.
        let mut floor_z = VMAP_INVALID_HEIGHT_VALUE;
        if grid_map_height > INVALID_HEIGHT
            && fuzzy_ge_like_cpp(z, grid_map_height - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
        {
            floor_z = grid_map_height;
        }

        let mut wmo_data = None;
        if vmap_data.floor_z > VMAP_INVALID_HEIGHT_VALUE
            && fuzzy_ge_like_cpp(z, vmap_data.floor_z - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
            && (fuzzy_lt_like_cpp(z, grid_map_height - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
                || vmap_data.floor_z > grid_map_height)
        {
            floor_z = vmap_data.floor_z;
            wmo_data = Some(vmap_data);
        }

        // Dynamic WMO `GameObjectModel` override (`TerrainMgr.cpp:360-368`, e.g. Lich King platform).
        if dyn_data.floor_z > VMAP_INVALID_HEIGHT_VALUE
            && fuzzy_ge_like_cpp(z, dyn_data.floor_z - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
            && (fuzzy_lt_like_cpp(z, grid_map_height - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
                || dyn_data.floor_z > grid_map_height)
            && (fuzzy_lt_like_cpp(z, vmap_data.floor_z - GROUND_HEIGHT_TOLERANCE_LIKE_CPP)
                || dyn_data.floor_z > vmap_data.floor_z)
        {
            floor_z = dyn_data.floor_z;
            wmo_data = Some(dyn_data);
        }

        // Area ID & indoors/outdoors resolution (`TerrainMgr.cpp:370-405`).
        let mut outdoors = true;
        let mut area_id: u32 = 0;
        let mut wmo_area_info = None;

        if let Some(wmo) = wmo_data {
            if let Some(ai) = wmo.area_info {
                wmo_area_info = Some(ai);
                let wmo_entry = self
                    .wmo_area_table_like_cpp()
                    .and_then(|lookup| {
                        lookup.lookup_with_fallback_like_cpp(ai.root_id, ai.adt_id, ai.group_id)
                    });

                outdoors = (ai.mogp_flags & WMO_MOGP_FLAG_OUTDOORS_LIKE_CPP) != 0;
                if let Some(we) = wmo_entry {
                    area_id = u32::from(we.area_table_id);
                    if (we.flags & WMO_AREA_FLAG_FORCE_OUTDOORS_LIKE_CPP) != 0 {
                        outdoors = true;
                    } else if (we.flags & WMO_AREA_FLAG_FORCE_INDOORS_LIKE_CPP) != 0 {
                        outdoors = false;
                    }
                }

                if area_id == 0 {
                    area_id = grid_area_id;
                }

                use_grid_liquid = !is_in_wmo_interior_like_cpp(ai.mogp_flags);
            }
        } else {
            outdoors = true;
            area_id = grid_area_id;
            if let Some(area_entry) = area_table.and_then(|store| store.get(area_id)) {
                outdoors = area_entry.is_force_outdoors_like_cpp()
                    || !area_entry.is_force_indoors_like_cpp();
            }
        }

        let has_terrain_area_authority = area_id != 0;
        if area_id == 0 {
            area_id = map_area_id_fallback(map_id);
        }

        let area_entry = area_table.and_then(|store| store.get(area_id));
        let zone_id = area_entry
            .filter(|area| area.parent_area_id != 0 && area.is_subzone_like_cpp())
            .map(|area| u32::from(area.parent_area_id))
            .unwrap_or(area_id);

        // Liquid processing (`TerrainMgr.cpp:409-471`).
        let mut liquid_status = Z_LIQUID_STATUS_NO_WATER_LIKE_CPP;
        let mut liquid_data = None;

        if let Some(wmo) = wmo_data
            && let Some(wmo_liq) = wmo.liquid_info
            && wmo_liq.level > wmo.floor_z
        {
            let raw_flags = vmap_liquid_flags_like_cpp(wmo_liq.liquid_type, liquid_types);
            if req_liquid_type == 0 || (raw_flags & req_liquid_type) != 0 {
                let mut liquid_type = wmo_liq.liquid_type;
                if map_id == 530 && liquid_type == 2 {
                    liquid_type = 15;
                }

                let mut liquid_flag_type = liquid_sound_bank_like_cpp(liquid_type, liquid_types);

                if liquid_type != 0
                    && liquid_type < 21
                    && liquid_flag_type < 4
                    && let Some(areas) = area_table
                    && let Some(area) = area_entry
                {
                    let mut override_liquid =
                        u32::from(areas.liquid_type_ids_like_cpp(area.id)[liquid_flag_type]);
                    if override_liquid == 0 && area.parent_area_id != 0 {
                        override_liquid = u32::from(
                            areas.liquid_type_ids_like_cpp(u32::from(area.parent_area_id))
                                [liquid_flag_type],
                        );
                    }
                    if override_liquid != 0
                        && let Some(override_data) =
                            liquid_types.and_then(|store| store.get(override_liquid))
                    {
                        liquid_type = override_liquid;
                        liquid_flag_type = usize::from(override_data.sound_bank);
                    }
                }

                let type_flags = if liquid_flag_type < 8 {
                    1_u8 << liquid_flag_type
                } else {
                    0
                };

                let delta = wmo_liq.level - z;
                let mut status = if delta > collision_height {
                    Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP
                } else if delta > 0.0 {
                    Z_LIQUID_STATUS_IN_WATER_LIKE_CPP
                } else if delta > -0.1 {
                    Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP
                } else {
                    Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP
                };

                if status != Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP
                    && (wmo.floor_z - z).abs() <= GROUND_HEIGHT_TOLERANCE_LIKE_CPP
                {
                    status |= Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP;
                }

                liquid_status = status;
                liquid_data = Some(LiquidDataLikeCpp {
                    entry: liquid_type,
                    type_flags,
                    level: wmo_liq.level,
                    depth_level: wmo.floor_z,
                });
            }
        }

        // Look up `.map` grid liquid unless suppressed by `IsInWMOInterior(mogpFlags)` (`TerrainMgr.cpp:460-471`).
        if use_grid_liquid {
            let (grid_status, grid_liquid) = self.liquid_status_like_cpp(
                map_id,
                x,
                y,
                z,
                req_liquid_type,
                collision_height,
                area_table,
                liquid_types,
            );
            if grid_status != Z_LIQUID_STATUS_NO_WATER_LIKE_CPP
                && let Some(grid_liq) = grid_liquid
                && wmo_data.is_none_or(|wmo| grid_liq.level > wmo.floor_z)
            {
                liquid_status = grid_status;
                liquid_data = Some(grid_liq);
            }
        }

        FullTerrainStatusLikeCpp {
            area_id,
            zone_id,
            floor_z,
            outdoors,
            liquid_status,
            liquid_data,
            wmo_area_info,
            has_terrain_area_authority,
        }
    }
}
