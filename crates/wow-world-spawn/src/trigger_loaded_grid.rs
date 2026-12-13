// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![allow(dead_code)]

//! Pure loaded-grid AreaTrigger lifecycle resolver for DB-backed static spawns.
//!
//! C++ anchors:
//! - `/home/server/woltk-trinity-legacy/src/server/game/Grids/ObjectGridLoader.cpp:145-151`
//!   `ObjectGridLoader::Visit(AreaTriggerMapType&)`: static area trigger spawn ids are loaded by cell.
//! - `/home/server/woltk-trinity-legacy/src/server/game/Entities/AreaTrigger/AreaTrigger.cpp:104-255`
//!   `AreaTrigger::Create`: map binding, GUID entry, static duration/data fields and AI init.
//! - `/home/server/woltk-trinity-legacy/src/server/game/Entities/AreaTrigger/AreaTrigger.cpp:272-296`
//!   `AreaTrigger::LoadFromDB`: spawn/create-properties lookup plus SpellForVisuals visual id.
//! - `/home/server/woltk-trinity-legacy/src/server/game/Entities/AreaTrigger/AreaTriggerTemplate.cpp:38-75`
//!   `AreaTriggerShapeInfo::GetMaxSearchRadius`.

use std::collections::BTreeMap;

use crate::spawn_store_loader::AreaTriggerSpawnRuntimeRowLikeCpp;
use wow_core::{ObjectGuid, Position, guid::HighGuid};
use wow_data::area_trigger_template::AREATRIGGER_CREATE_PROPERTIES_FLAG_UNK3_LIKE_CPP;
use wow_data::{
    AreaTriggerCreatePropertiesLikeCpp, AreaTriggerIdLikeCpp, AreaTriggerOrbitInfoLikeCpp,
    AreaTriggerPosition3LikeCpp, AreaTriggerShapeInfoLikeCpp, AreaTriggerTemplateLikeCpp,
};
use wow_entities::{
    AREA_TRIGGER_FLAG_IS_SERVER_SIDE, AreaTrigger, AreaTriggerCreatePropertiesFlags, AreaTriggerId,
    AreaTriggerOrbitInfo, AreaTriggerPosition2, AreaTriggerPosition3, AreaTriggerShapeInfo,
    AreaTriggerShapeType, MapObjectRecord, VisualAnimValues,
};
use wow_map::{Map, SpawnData, SpawnObjectType, map::LoadedGridRespawnRecordsLikeCpp};

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAreaTriggerCreatePropertiesLikeCpp {
    pub id: AreaTriggerId,
    pub template_id: Option<AreaTriggerId>,
    pub template_flags: u32,
    pub flags: u32,
    pub move_curve_id: u32,
    pub scale_curve_id: u32,
    pub morph_curve_id: u32,
    pub facing_curve_id: u32,
    pub anim_id: i32,
    pub anim_kit_id: i32,
    pub decal_properties_id: u32,
    pub time_to_target: u32,
    pub shape: AreaTriggerShapeInfoLikeCpp,
    pub spline_points: Vec<AreaTriggerPosition3LikeCpp>,
    pub orbit_info: Option<AreaTriggerOrbitInfoLikeCpp>,
}

impl ResolvedAreaTriggerCreatePropertiesLikeCpp {
    pub fn shape_type_like_cpp(&self) -> AreaTriggerShapeType {
        area_trigger_shape_type_like_cpp(self.shape.shape_type)
    }

    pub fn bounds_radius_2d_like_cpp(&self) -> f32 {
        area_trigger_shape_max_search_radius_like_cpp(&self.shape)
    }

    pub fn visual_anim_field_c_like_cpp(&self) -> bool {
        (self.flags & AREATRIGGER_CREATE_PROPERTIES_FLAG_UNK3_LIKE_CPP) != 0
    }

    pub fn decal_properties_id_like_cpp(&self) -> u32 {
        if (self.template_flags & AREA_TRIGGER_FLAG_IS_SERVER_SIDE) != 0 {
            24
        } else {
            self.decal_properties_id
        }
    }

    pub fn guid_entry_like_cpp(&self) -> u32 {
        self.template_id.map(|id| id.id).unwrap_or(0)
    }

    pub fn time_to_target_like_cpp(&self) -> u32 {
        self.time_to_target
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAreaTriggerSpawnLikeCpp {
    pub spawn_id: u64,
    pub create_properties_id: AreaTriggerId,
    pub map_id: u32,
    pub instance_id: u32,
    pub position: Position,
    pub spell_for_visuals: Option<i32>,
    pub spell_visual_id: i32,
    pub add_to_map: bool,
    pub phase_use_flags: u8,
    pub phase_id: u32,
    pub phase_group: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AreaTriggerLoadedGridResolvedLikeCpp {
    pub area_trigger: AreaTrigger,
    pub map_object_record: Option<MapObjectRecord>,
    pub map_insertion_requested: bool,
    pub db_phase_shift_requested: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AreaTriggerLoadedGridResolveErrorLikeCpp {
    MissingSpawnData {
        spawn_id: u64,
    },
    MissingCreateProperties {
        create_properties_id: AreaTriggerId,
    },
    WrongSpawnObjectType {
        spawn_id: u64,
        object_type: SpawnObjectType,
    },
    MismatchedRuntimeSpawn {
        expected_spawn_id: u64,
        runtime_spawn_id: u64,
    },
    MismatchedCreatePropertiesId {
        spawn_id: u64,
        spawn_create_properties_id: u32,
        runtime_create_properties_id: AreaTriggerIdLikeCpp,
        create_properties_id: AreaTriggerIdLikeCpp,
    },
    MismatchedTemplateId {
        create_properties_id: AreaTriggerIdLikeCpp,
        expected_template_id: Option<AreaTriggerIdLikeCpp>,
        template_id: Option<AreaTriggerIdLikeCpp>,
    },
    MapMismatch {
        spawn_id: u64,
        spawn_map_id: u32,
        spawn_instance_id: u32,
        map_id: u32,
        instance_id: u32,
    },
    MapIdOutOfRange {
        spawn_id: u64,
        map_id: u32,
    },
    MapOwnedLowGuidGeneration {
        spawn_id: u64,
        error: String,
    },
    MissingMapObjectRecord {
        spawn_id: u64,
    },
    InvalidMapObjectGuid {
        guid: ObjectGuid,
        expected_high: HighGuid,
        expected_map_id: u32,
        expected_entry: u32,
    },
    MapBinding(String),
    MapObjectRecord(String),
}

pub fn resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
    spawn: &SpawnData,
    runtime_row: &AreaTriggerSpawnRuntimeRowLikeCpp,
    create_properties: &AreaTriggerCreatePropertiesLikeCpp,
    template: Option<&AreaTriggerTemplateLikeCpp>,
    instance_id: u32,
    add_to_map: bool,
    spell_visual_id: i32,
) -> Result<
    (
        ResolvedAreaTriggerCreatePropertiesLikeCpp,
        ResolvedAreaTriggerSpawnLikeCpp,
    ),
    AreaTriggerLoadedGridResolveErrorLikeCpp,
> {
    if spawn.object_type != SpawnObjectType::AreaTrigger {
        return Err(
            AreaTriggerLoadedGridResolveErrorLikeCpp::WrongSpawnObjectType {
                spawn_id: spawn.spawn_id,
                object_type: spawn.object_type,
            },
        );
    }
    if runtime_row.spawn_id != spawn.spawn_id {
        return Err(
            AreaTriggerLoadedGridResolveErrorLikeCpp::MismatchedRuntimeSpawn {
                expected_spawn_id: spawn.spawn_id,
                runtime_spawn_id: runtime_row.spawn_id,
            },
        );
    }
    if spawn.id != runtime_row.create_properties_id.id
        || create_properties.id != runtime_row.create_properties_id
    {
        return Err(
            AreaTriggerLoadedGridResolveErrorLikeCpp::MismatchedCreatePropertiesId {
                spawn_id: spawn.spawn_id,
                spawn_create_properties_id: spawn.id,
                runtime_create_properties_id: runtime_row.create_properties_id,
                create_properties_id: create_properties.id,
            },
        );
    }

    let template_id = template.map(|template| template.id);
    if create_properties.template_id != template_id {
        return Err(
            AreaTriggerLoadedGridResolveErrorLikeCpp::MismatchedTemplateId {
                create_properties_id: create_properties.id,
                expected_template_id: create_properties.template_id,
                template_id,
            },
        );
    }

    Ok((
        ResolvedAreaTriggerCreatePropertiesLikeCpp {
            id: area_trigger_id_from_data_like_cpp(create_properties.id),
            template_id: create_properties
                .template_id
                .map(area_trigger_id_from_data_like_cpp),
            template_flags: template.map(|template| template.flags).unwrap_or(0),
            flags: create_properties.flags,
            move_curve_id: create_properties.move_curve_id,
            scale_curve_id: create_properties.scale_curve_id,
            morph_curve_id: create_properties.morph_curve_id,
            facing_curve_id: create_properties.facing_curve_id,
            anim_id: create_properties.anim_id,
            anim_kit_id: create_properties.anim_kit_id,
            decal_properties_id: create_properties.decal_properties_id,
            time_to_target: create_properties.time_to_target,
            shape: create_properties.shape.clone(),
            spline_points: create_properties.spline_points.clone(),
            orbit_info: create_properties.orbit_info,
        },
        ResolvedAreaTriggerSpawnLikeCpp {
            spawn_id: spawn.spawn_id,
            create_properties_id: area_trigger_id_from_data_like_cpp(
                runtime_row.create_properties_id,
            ),
            map_id: spawn.map_id,
            instance_id,
            position: Position::new(
                spawn.spawn_point.x,
                spawn.spawn_point.y,
                spawn.spawn_point.z,
                spawn.spawn_point.orientation,
            ),
            spell_for_visuals: runtime_row.spell_for_visuals,
            spell_visual_id,
            add_to_map,
            phase_use_flags: spawn.phase_use_flags,
            phase_id: spawn.phase_id,
            phase_group: spawn.phase_group,
        },
    ))
}

pub fn build_loaded_grid_area_trigger_record_from_spawn_data_like_cpp(
    map: &mut Map,
    realm_id: u16,
    spawn: &SpawnData,
    runtime_row: &AreaTriggerSpawnRuntimeRowLikeCpp,
    create_properties: &AreaTriggerCreatePropertiesLikeCpp,
    template: Option<&AreaTriggerTemplateLikeCpp>,
    spell_visual_id: i32,
) -> Result<LoadedGridRespawnRecordsLikeCpp, AreaTriggerLoadedGridResolveErrorLikeCpp> {
    let (create_properties, spawn) =
        resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
            spawn,
            runtime_row,
            create_properties,
            template,
            map.instance_id(),
            true,
            spell_visual_id,
        )?;
    build_loaded_grid_area_trigger_record_like_cpp(map, realm_id, &create_properties, &spawn)
}

pub fn build_loaded_grid_area_trigger_record_like_cpp(
    map: &mut Map,
    realm_id: u16,
    create_properties: &ResolvedAreaTriggerCreatePropertiesLikeCpp,
    spawn: &ResolvedAreaTriggerSpawnLikeCpp,
) -> Result<LoadedGridRespawnRecordsLikeCpp, AreaTriggerLoadedGridResolveErrorLikeCpp> {
    if map.map_id() != spawn.map_id || map.instance_id() != spawn.instance_id {
        return Err(AreaTriggerLoadedGridResolveErrorLikeCpp::MapMismatch {
            spawn_id: spawn.spawn_id,
            spawn_map_id: spawn.map_id,
            spawn_instance_id: spawn.instance_id,
            map_id: map.map_id(),
            instance_id: map.instance_id(),
        });
    }
    let Ok(map_id) = u16::try_from(map.map_id()) else {
        return Err(AreaTriggerLoadedGridResolveErrorLikeCpp::MapIdOutOfRange {
            spawn_id: spawn.spawn_id,
            map_id: map.map_id(),
        });
    };
    let low = map
        .generate_low_guid_like_cpp(HighGuid::AreaTrigger)
        .map_err(
            |error| AreaTriggerLoadedGridResolveErrorLikeCpp::MapOwnedLowGuidGeneration {
                spawn_id: spawn.spawn_id,
                error: format!("{error:?}"),
            },
        )?;
    let map_object_guid = ObjectGuid::create_area_trigger_like_cpp(
        realm_id,
        map_id,
        create_properties.guid_entry_like_cpp(),
        low,
    );
    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new(
        [create_properties.clone()],
        [spawn.clone()],
    );
    let resolved =
        resolver.resolve_loaded_grid_area_trigger_like_cpp(spawn.spawn_id, map_object_guid)?;
    let primary_record = resolved.map_object_record.ok_or(
        AreaTriggerLoadedGridResolveErrorLikeCpp::MissingMapObjectRecord {
            spawn_id: spawn.spawn_id,
        },
    )?;
    Ok(LoadedGridRespawnRecordsLikeCpp::primary_only(
        primary_record,
    ))
}

#[derive(Debug, Clone, Default)]
pub struct AreaTriggerLoadedGridLifecycleResolverLikeCpp {
    create_properties:
        BTreeMap<AreaTriggerIdKeyLikeCpp, ResolvedAreaTriggerCreatePropertiesLikeCpp>,
    spawns: BTreeMap<u64, ResolvedAreaTriggerSpawnLikeCpp>,
}

impl AreaTriggerLoadedGridLifecycleResolverLikeCpp {
    pub fn new(
        create_properties: impl IntoIterator<Item = ResolvedAreaTriggerCreatePropertiesLikeCpp>,
        spawns: impl IntoIterator<Item = ResolvedAreaTriggerSpawnLikeCpp>,
    ) -> Self {
        Self {
            create_properties: create_properties
                .into_iter()
                .map(|properties| (AreaTriggerIdKeyLikeCpp::from(properties.id), properties))
                .collect(),
            spawns: spawns
                .into_iter()
                .map(|spawn| (spawn.spawn_id, spawn))
                .collect(),
        }
    }

    pub fn resolve_loaded_grid_area_trigger_like_cpp(
        &self,
        spawn_id: u64,
        map_object_guid: ObjectGuid,
    ) -> Result<AreaTriggerLoadedGridResolvedLikeCpp, AreaTriggerLoadedGridResolveErrorLikeCpp>
    {
        let spawn = self
            .spawns
            .get(&spawn_id)
            .ok_or(AreaTriggerLoadedGridResolveErrorLikeCpp::MissingSpawnData { spawn_id })?;
        let create_properties = self
            .create_properties
            .get(&AreaTriggerIdKeyLikeCpp::from(spawn.create_properties_id))
            .ok_or(
                AreaTriggerLoadedGridResolveErrorLikeCpp::MissingCreateProperties {
                    create_properties_id: spawn.create_properties_id,
                },
            )?;

        validate_map_object_guid_like_cpp(spawn, create_properties, map_object_guid)?;

        let mut area_trigger = AreaTrigger::new();
        area_trigger
            .world_mut()
            .set_map(spawn.map_id, spawn.instance_id)
            .map_err(|source| {
                AreaTriggerLoadedGridResolveErrorLikeCpp::MapBinding(format!("{source:?}"))
            })?;
        area_trigger.world_mut().relocate(spawn.position);
        area_trigger.relocate_stationary_position(spawn.position);
        area_trigger
            .world_mut()
            .object_mut()
            .create(map_object_guid);
        if let Some(template_id) = create_properties.template_id {
            area_trigger
                .world_mut()
                .object_mut()
                .set_entry(template_id.id);
            area_trigger.set_template(template_id, create_properties.template_flags);
        }
        area_trigger.world_mut().object_mut().set_scale(1.0);
        area_trigger.set_spawn_id(spawn.spawn_id);
        area_trigger.set_create_properties_id(create_properties.id);
        area_trigger.set_duration(-1);
        area_trigger.set_shape_info(area_trigger_shape_info_from_data_like_cpp(
            &create_properties.shape,
        ));
        area_trigger.set_create_properties_flags(AreaTriggerCreatePropertiesFlags {
            flags: create_properties.flags,
            scale_curve_id: create_properties.scale_curve_id,
            morph_curve_id: create_properties.morph_curve_id,
            facing_curve_id: create_properties.facing_curve_id,
            move_curve_id: create_properties.move_curve_id,
        });
        if create_properties.spline_points.len() >= 2 || create_properties.orbit_info.is_some() {
            area_trigger.set_time_to_target(create_properties.time_to_target_like_cpp());
        }
        area_trigger.set_spline_points(area_trigger_spline_points_from_offsets_like_cpp(
            spawn.position,
            &create_properties.spline_points,
        ));
        area_trigger.set_orbit_info(create_properties.orbit_info.map(|orbit| {
            AreaTriggerOrbitInfo {
                counter_clockwise: orbit.counter_clockwise,
                can_loop: orbit.can_loop,
                time_to_target: create_properties.time_to_target_like_cpp(),
                elapsed_time_for_movement: orbit.elapsed_time_for_movement,
                start_delay: orbit.start_delay,
                radius: orbit.radius,
                blend_from_radius: orbit.blend_from_radius,
                initial_angle: orbit.initial_angle,
                z_offset: orbit.z_offset,
            }
        }));
        if let Some(spell_for_visuals) = spawn.spell_for_visuals {
            area_trigger.set_spell_for_visuals(spell_for_visuals);
        }
        area_trigger.set_spell_visual_id(spawn.spell_visual_id);
        area_trigger.set_bounds_radius_2d(create_properties.bounds_radius_2d_like_cpp());
        area_trigger.set_decal_properties_id(create_properties.decal_properties_id_like_cpp());
        area_trigger.set_visual_anim(VisualAnimValues {
            field_c: create_properties.visual_anim_field_c_like_cpp(),
            animation_data_id: create_properties.anim_id as u32,
            anim_kit_id: create_properties.anim_kit_id as u32,
            anim_progress: 0,
        });
        area_trigger.ai_initialize();

        let map_insertion_requested = spawn.add_to_map;
        let map_object_record = if map_insertion_requested {
            Some(
                MapObjectRecord::new_area_trigger(area_trigger.clone()).map_err(|error| {
                    AreaTriggerLoadedGridResolveErrorLikeCpp::MapObjectRecord(format!("{error:?}"))
                })?,
            )
        } else {
            None
        };

        Ok(AreaTriggerLoadedGridResolvedLikeCpp {
            area_trigger,
            map_object_record,
            map_insertion_requested,
            db_phase_shift_requested: spawn.phase_use_flags != 0
                || spawn.phase_id != 0
                || spawn.phase_group != 0,
        })
    }
}

fn area_trigger_spline_points_from_offsets_like_cpp(
    position: Position,
    offsets: &[AreaTriggerPosition3LikeCpp],
) -> Vec<AreaTriggerPosition3> {
    let angle_sin = position.orientation.sin();
    let angle_cos = position.orientation.cos();
    offsets
        .iter()
        .map(|offset| AreaTriggerPosition3 {
            x: position.x + (offset.x * angle_cos - offset.y * angle_sin),
            y: position.y + (offset.y * angle_cos + offset.x * angle_sin),
            z: position.z + offset.z,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct AreaTriggerIdKeyLikeCpp {
    id: u32,
    is_custom: bool,
}

impl From<AreaTriggerId> for AreaTriggerIdKeyLikeCpp {
    fn from(id: AreaTriggerId) -> Self {
        Self {
            id: id.id,
            is_custom: id.is_custom,
        }
    }
}

fn area_trigger_id_from_data_like_cpp(id: AreaTriggerIdLikeCpp) -> AreaTriggerId {
    AreaTriggerId {
        id: id.id,
        is_custom: id.is_custom,
    }
}

pub fn area_trigger_shape_max_search_radius_like_cpp(shape: &AreaTriggerShapeInfoLikeCpp) -> f32 {
    match area_trigger_shape_type_like_cpp(shape.shape_type) {
        AreaTriggerShapeType::Sphere => shape.data[0].max(shape.data[1]),
        AreaTriggerShapeType::Box => {
            let current = shape.data[0] * shape.data[0] + shape.data[1] * shape.data[1];
            let target = shape.data[3] * shape.data[3] + shape.data[4] * shape.data[4];
            current.max(target).sqrt()
        }
        AreaTriggerShapeType::Polygon => shape
            .polygon_vertices
            .iter()
            .chain(shape.polygon_vertices_target.iter())
            .map(|vertex| (vertex.x * vertex.x + vertex.y * vertex.y).sqrt())
            .fold(0.0, f32::max),
        AreaTriggerShapeType::Cylinder => shape.data[0].max(shape.data[3]),
        AreaTriggerShapeType::Disk => shape.data[1].max(shape.data[3]),
        AreaTriggerShapeType::BoundedPlane => {
            let current = shape.data[0] * shape.data[0] / 4.0 + shape.data[1] * shape.data[1] / 4.0;
            let target = shape.data[3] * shape.data[3] / 4.0 + shape.data[4] * shape.data[4] / 4.0;
            current.max(target).sqrt()
        }
        AreaTriggerShapeType::Unknown => 0.0,
    }
}

fn area_trigger_shape_type_like_cpp(shape_type: u8) -> AreaTriggerShapeType {
    match shape_type {
        0 => AreaTriggerShapeType::Sphere,
        1 => AreaTriggerShapeType::Box,
        3 => AreaTriggerShapeType::Polygon,
        4 => AreaTriggerShapeType::Cylinder,
        5 => AreaTriggerShapeType::Disk,
        6 => AreaTriggerShapeType::BoundedPlane,
        _ => AreaTriggerShapeType::Unknown,
    }
}

fn area_trigger_shape_info_from_data_like_cpp(
    shape: &AreaTriggerShapeInfoLikeCpp,
) -> AreaTriggerShapeInfo {
    AreaTriggerShapeInfo {
        shape_type: area_trigger_shape_type_like_cpp(shape.shape_type),
        data: shape.data,
        polygon_vertices: shape
            .polygon_vertices
            .iter()
            .map(|position| AreaTriggerPosition2 {
                x: position.x,
                y: position.y,
            })
            .collect(),
        polygon_vertices_target: shape
            .polygon_vertices_target
            .iter()
            .map(|position| AreaTriggerPosition2 {
                x: position.x,
                y: position.y,
            })
            .collect(),
    }
}

fn validate_map_object_guid_like_cpp(
    spawn: &ResolvedAreaTriggerSpawnLikeCpp,
    create_properties: &ResolvedAreaTriggerCreatePropertiesLikeCpp,
    guid: ObjectGuid,
) -> Result<(), AreaTriggerLoadedGridResolveErrorLikeCpp> {
    let expected_entry = create_properties.guid_entry_like_cpp();
    if guid.high_type() != HighGuid::AreaTrigger
        || u32::from(guid.map_id()) != spawn.map_id
        || guid.entry() != expected_entry
    {
        return Err(
            AreaTriggerLoadedGridResolveErrorLikeCpp::InvalidMapObjectGuid {
                guid,
                expected_high: HighGuid::AreaTrigger,
                expected_map_id: spawn.map_id,
                expected_entry,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
