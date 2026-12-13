// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use wow_data::{
    AreaTriggerCreatePropertiesLikeCpp, AreaTriggerIdLikeCpp, AreaTriggerPosition2LikeCpp,
    AreaTriggerPosition3LikeCpp, AreaTriggerShapeInfoLikeCpp, AreaTriggerTemplateLikeCpp,
    ScriptIdLikeCpp,
};
use wow_map::{SpawnGroupTemplateData, SpawnPosition};

fn area_trigger_id(id: u32) -> AreaTriggerId {
    AreaTriggerId {
        id,
        is_custom: false,
    }
}

fn sphere_shape(radius: f32, radius_target: f32) -> AreaTriggerShapeInfoLikeCpp {
    let mut data = [0.0; wow_data::area_trigger_template::MAX_AREATRIGGER_ENTITY_DATA_LIKE_CPP];
    data[0] = radius;
    data[1] = radius_target;
    AreaTriggerShapeInfoLikeCpp {
        shape_type: 0,
        data,
        polygon_vertices: Vec::new(),
        polygon_vertices_target: Vec::new(),
    }
}

fn create_properties() -> ResolvedAreaTriggerCreatePropertiesLikeCpp {
    ResolvedAreaTriggerCreatePropertiesLikeCpp {
        id: area_trigger_id(2001),
        template_id: Some(area_trigger_id(9001)),
        template_flags: AREA_TRIGGER_FLAG_IS_SERVER_SIDE,
        flags: AREATRIGGER_CREATE_PROPERTIES_FLAG_UNK3_LIKE_CPP,
        move_curve_id: 0,
        scale_curve_id: 0,
        morph_curve_id: 0,
        facing_curve_id: 0,
        anim_id: 11,
        anim_kit_id: 22,
        decal_properties_id: 77,
        time_to_target: 0,
        shape: sphere_shape(6.0, 9.0),
        spline_points: Vec::new(),
        orbit_info: None,
    }
}

fn spawn(add_to_map: bool) -> ResolvedAreaTriggerSpawnLikeCpp {
    ResolvedAreaTriggerSpawnLikeCpp {
        spawn_id: 12345,
        create_properties_id: area_trigger_id(2001),
        map_id: 571,
        instance_id: 7,
        position: Position::new(1.0, 2.0, 3.0, 4.0),
        spell_for_visuals: Some(6789),
        spell_visual_id: 4321,
        add_to_map,
        phase_use_flags: 0,
        phase_id: 0,
        phase_group: 0,
    }
}

fn area_trigger_guid(entry: u32) -> ObjectGuid {
    ObjectGuid::create_area_trigger_like_cpp(1, 571, entry, 99)
}

fn data_area_trigger_id(id: u32) -> AreaTriggerIdLikeCpp {
    AreaTriggerIdLikeCpp {
        id,
        is_custom: false,
    }
}

fn spawn_data(object_type: SpawnObjectType) -> SpawnData {
    SpawnData {
        object_type,
        spawn_id: 12345,
        map_id: 571,
        db_data: true,
        spawn_group: SpawnGroupTemplateData::legacy_group(),
        id: 2001,
        spawn_point: SpawnPosition::new(1.0, 2.0, 3.0, 4.0),
        phase_use_flags: 2,
        phase_id: 33,
        phase_group: 44,
        terrain_swap_map: -1,
        pool_id: 0,
        spawn_time_secs: 0,
        spawn_difficulties: Vec::new(),
        script_id: 0,
        string_id: String::new(),
    }
}

fn runtime_row() -> AreaTriggerSpawnRuntimeRowLikeCpp {
    AreaTriggerSpawnRuntimeRowLikeCpp {
        spawn_id: 12345,
        create_properties_id: data_area_trigger_id(2001),
        spell_for_visuals: Some(6789),
    }
}

fn data_create_properties(
    template_id: Option<AreaTriggerIdLikeCpp>,
) -> AreaTriggerCreatePropertiesLikeCpp {
    AreaTriggerCreatePropertiesLikeCpp {
        id: data_area_trigger_id(2001),
        template_id,
        flags: AREATRIGGER_CREATE_PROPERTIES_FLAG_UNK3_LIKE_CPP,
        move_curve_id: 0,
        scale_curve_id: 0,
        morph_curve_id: 0,
        facing_curve_id: 0,
        anim_id: 11,
        anim_kit_id: 22,
        decal_properties_id: 77,
        time_to_target: 0,
        time_to_target_scale: 0,
        shape: sphere_shape(6.0, 9.0),
        spline_points: Vec::new(),
        orbit_info: None,
        script_id: ScriptIdLikeCpp(0),
        script_name: String::new(),
    }
}

fn data_template() -> AreaTriggerTemplateLikeCpp {
    AreaTriggerTemplateLikeCpp {
        id: data_area_trigger_id(9001),
        flags: AREA_TRIGGER_FLAG_IS_SERVER_SIDE,
        actions: Vec::new(),
    }
}

#[test]
fn loaded_grid_area_trigger_create_matches_static_load_from_db_like_cpp() {
    let resolver =
        AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([create_properties()], [spawn(true)]);
    let resolved = resolver
        .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(9001))
        .unwrap();
    let area_trigger = resolved.area_trigger;

    assert!(resolved.map_insertion_requested);
    assert!(resolved.map_object_record.is_some());
    assert!(!resolved.db_phase_shift_requested);
    assert_eq!(area_trigger.world().guid(), area_trigger_guid(9001));
    assert_eq!(area_trigger.world().map_id(), 571);
    assert_eq!(area_trigger.world().instance_id(), 7);
    assert_eq!(
        area_trigger.world().position(),
        Position::new(1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(
        area_trigger.stationary_position(),
        Position::new(1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(area_trigger.spawn_id(), 12345);
    assert!(area_trigger.is_static_spawn());
    assert_eq!(
        area_trigger.create_properties_id(),
        Some(area_trigger_id(2001))
    );
    assert_eq!(area_trigger.template_id(), Some(area_trigger_id(9001)));
    assert_eq!(
        area_trigger.template_flags(),
        AREA_TRIGGER_FLAG_IS_SERVER_SIDE
    );
    assert_eq!(area_trigger.duration_ms(), -1);
    assert_eq!(area_trigger.total_duration_ms(), -1);
    assert_eq!(area_trigger.data().duration, 0);
    assert_eq!(area_trigger.shape_type(), AreaTriggerShapeType::Sphere);
    assert_eq!(area_trigger.spell_id(), 0);
    assert_eq!(area_trigger.data().spell_for_visuals, 6789);
    assert_eq!(area_trigger.data().spell_visual_id, 4321);
    assert_eq!(area_trigger.data().bounds_radius_2d, 9.0);
    assert_eq!(area_trigger.data().decal_properties_id, 24);
    assert_eq!(
        area_trigger.data().visual_anim,
        VisualAnimValues {
            field_c: true,
            animation_data_id: 11,
            anim_kit_id: 22,
            anim_progress: 0,
        }
    );
    assert!(area_trigger.is_ai_initialized());
}

#[test]
fn loaded_grid_area_trigger_spline_offsets_are_rotated_and_time_to_target_set_like_cpp() {
    let mut create_properties = create_properties();
    create_properties.time_to_target = 931;
    create_properties.spline_points = vec![
        AreaTriggerPosition3LikeCpp {
            x: 1.0,
            y: 0.0,
            z: 0.5,
        },
        AreaTriggerPosition3LikeCpp {
            x: 0.0,
            y: 1.0,
            z: 1.5,
        },
    ];
    let mut spawn = spawn(true);
    spawn.position = Position::new(10.0, 20.0, 30.0, std::f32::consts::FRAC_PI_2);

    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([create_properties], [spawn]);
    let resolved = resolver
        .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(9001))
        .unwrap();
    let area_trigger = resolved.area_trigger;
    let spline_points = area_trigger.spline_points();

    assert_eq!(area_trigger.data().time_to_target, 931);
    assert_eq!(spline_points.len(), 2);
    assert!((spline_points[0].x - 10.0).abs() < 0.0001);
    assert!((spline_points[0].y - 21.0).abs() < 0.0001);
    assert!((spline_points[0].z - 30.5).abs() < 0.0001);
    assert!((spline_points[1].x - 9.0).abs() < 0.0001);
    assert!((spline_points[1].y - 20.0).abs() < 0.0001);
    assert!((spline_points[1].z - 31.5).abs() < 0.0001);
}

#[test]
fn loaded_grid_area_trigger_inputs_from_spawn_data_match_cpp_load_from_db_metadata() {
    let (properties, spawn) = resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
        &spawn_data(SpawnObjectType::AreaTrigger),
        &runtime_row(),
        &data_create_properties(Some(data_area_trigger_id(9001))),
        Some(&data_template()),
        7,
        true,
        4321,
    )
    .unwrap();

    assert_eq!(properties.id, area_trigger_id(2001));
    assert_eq!(properties.template_id, Some(area_trigger_id(9001)));
    assert_eq!(properties.template_flags, AREA_TRIGGER_FLAG_IS_SERVER_SIDE);
    assert_eq!(properties.guid_entry_like_cpp(), 9001);
    assert_eq!(spawn.spawn_id, 12345);
    assert_eq!(spawn.create_properties_id, area_trigger_id(2001));
    assert_eq!(spawn.map_id, 571);
    assert_eq!(spawn.instance_id, 7);
    assert_eq!(spawn.position, Position::new(1.0, 2.0, 3.0, 4.0));
    assert_eq!(spawn.spell_for_visuals, Some(6789));
    assert_eq!(spawn.spell_visual_id, 4321);
    assert!(spawn.add_to_map);
    assert_eq!(spawn.phase_use_flags, 2);
    assert_eq!(spawn.phase_id, 33);
    assert_eq!(spawn.phase_group, 44);

    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([properties], [spawn]);
    let resolved = resolver
        .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(9001))
        .unwrap();
    assert_eq!(
        resolved.area_trigger.template_id(),
        Some(area_trigger_id(9001))
    );
    assert_eq!(
        resolved.area_trigger.create_properties_id(),
        Some(area_trigger_id(2001))
    );
    assert!(resolved.db_phase_shift_requested);
}

#[test]
fn loaded_grid_area_trigger_inputs_without_template_use_zero_guid_entry_like_cpp() {
    let (properties, spawn) = resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
        &spawn_data(SpawnObjectType::AreaTrigger),
        &runtime_row(),
        &data_create_properties(None),
        None,
        0,
        false,
        0,
    )
    .unwrap();

    assert_eq!(properties.template_id, None);
    assert_eq!(properties.template_flags, 0);
    assert_eq!(properties.guid_entry_like_cpp(), 0);
    assert!(!spawn.add_to_map);
}

#[test]
fn loaded_grid_area_trigger_inputs_reject_non_area_trigger_spawn_like_cpp() {
    assert_eq!(
        resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
            &spawn_data(SpawnObjectType::Creature),
            &runtime_row(),
            &data_create_properties(Some(data_area_trigger_id(9001))),
            Some(&data_template()),
            0,
            true,
            0,
        )
        .unwrap_err(),
        AreaTriggerLoadedGridResolveErrorLikeCpp::WrongSpawnObjectType {
            spawn_id: 12345,
            object_type: SpawnObjectType::Creature,
        }
    );
}

#[test]
fn loaded_grid_area_trigger_inputs_reject_mismatched_template_like_cpp() {
    assert_eq!(
        resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
            &spawn_data(SpawnObjectType::AreaTrigger),
            &runtime_row(),
            &data_create_properties(Some(data_area_trigger_id(9001))),
            None,
            0,
            true,
            0,
        )
        .unwrap_err(),
        AreaTriggerLoadedGridResolveErrorLikeCpp::MismatchedTemplateId {
            create_properties_id: data_area_trigger_id(2001),
            expected_template_id: Some(data_area_trigger_id(9001)),
            template_id: None,
        }
    );
}

#[test]
fn loaded_grid_area_trigger_inputs_reject_mismatched_create_properties_like_cpp() {
    let mut row = runtime_row();
    row.create_properties_id = data_area_trigger_id(2222);

    assert_eq!(
        resolve_area_trigger_loaded_grid_inputs_from_spawn_data_like_cpp(
            &spawn_data(SpawnObjectType::AreaTrigger),
            &row,
            &data_create_properties(Some(data_area_trigger_id(9001))),
            Some(&data_template()),
            0,
            true,
            0,
        )
        .unwrap_err(),
        AreaTriggerLoadedGridResolveErrorLikeCpp::MismatchedCreatePropertiesId {
            spawn_id: 12345,
            spawn_create_properties_id: 2001,
            runtime_create_properties_id: data_area_trigger_id(2222),
            create_properties_id: data_area_trigger_id(2001),
        }
    );
}

#[test]
fn loaded_grid_area_trigger_record_builder_uses_map_owned_low_guid_like_cpp() {
    let mut map = Map::new(571, 7, 0, 60_000);
    assert_eq!(
        map.generate_low_guid_like_cpp(HighGuid::AreaTrigger)
            .unwrap(),
        1
    );
    let records = build_loaded_grid_area_trigger_record_from_spawn_data_like_cpp(
        &mut map,
        7,
        &spawn_data(SpawnObjectType::AreaTrigger),
        &runtime_row(),
        &data_create_properties(Some(data_area_trigger_id(9001))),
        Some(&data_template()),
        4321,
    )
    .unwrap();

    assert!(records.pre_add_records.is_empty());
    let area_trigger = records.primary_record.area_trigger().unwrap();
    assert_eq!(area_trigger.world().guid().realm_id(), 7);
    assert_eq!(area_trigger.world().guid().counter(), 2);
    assert_eq!(area_trigger.world().guid().entry(), 9001);
    assert_eq!(
        area_trigger.world().guid().high_type(),
        HighGuid::AreaTrigger
    );
    assert_eq!(u32::from(area_trigger.world().guid().map_id()), 571);
    assert_eq!(area_trigger.spawn_id(), 12345);
    assert_eq!(area_trigger.world().map_id(), 571);
    assert_eq!(area_trigger.world().instance_id(), 7);
}

#[test]
fn loaded_grid_area_trigger_record_builder_rejects_wrong_map_like_cpp() {
    let mut map = Map::new(1, 7, 0, 60_000);
    let err = build_loaded_grid_area_trigger_record_from_spawn_data_like_cpp(
        &mut map,
        7,
        &spawn_data(SpawnObjectType::AreaTrigger),
        &runtime_row(),
        &data_create_properties(Some(data_area_trigger_id(9001))),
        Some(&data_template()),
        4321,
    )
    .unwrap_err();

    assert_eq!(
        err,
        AreaTriggerLoadedGridResolveErrorLikeCpp::MapMismatch {
            spawn_id: 12345,
            spawn_map_id: 571,
            spawn_instance_id: 7,
            map_id: 1,
            instance_id: 7,
        }
    );
}

#[test]
fn loaded_grid_area_trigger_guid_entry_uses_template_id_not_create_properties_id_like_cpp() {
    let resolver =
        AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([create_properties()], [spawn(true)]);
    let err = resolver
        .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(2001))
        .unwrap_err();
    assert_eq!(
        err,
        AreaTriggerLoadedGridResolveErrorLikeCpp::InvalidMapObjectGuid {
            guid: area_trigger_guid(2001),
            expected_high: HighGuid::AreaTrigger,
            expected_map_id: 571,
            expected_entry: 9001,
        }
    );
}

#[test]
fn loaded_grid_area_trigger_without_template_uses_zero_guid_entry_like_cpp() {
    let mut properties = create_properties();
    properties.template_id = None;
    properties.template_flags = 0;
    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([properties], [spawn(false)]);
    let resolved = resolver
        .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(0))
        .unwrap();

    assert!(!resolved.map_insertion_requested);
    assert!(resolved.map_object_record.is_none());
    assert_eq!(resolved.area_trigger.template_id(), None);
    assert_eq!(resolved.area_trigger.template_flags(), 0);
    assert_eq!(resolved.area_trigger.world().object().entry(), 0);
    assert_eq!(resolved.area_trigger.data().decal_properties_id, 77);
}

#[test]
fn loaded_grid_area_trigger_reports_missing_spawn_and_create_properties_like_cpp() {
    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([create_properties()], []);
    assert_eq!(
        resolver
            .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(9001))
            .unwrap_err(),
        AreaTriggerLoadedGridResolveErrorLikeCpp::MissingSpawnData { spawn_id: 12345 }
    );

    let resolver = AreaTriggerLoadedGridLifecycleResolverLikeCpp::new([], [spawn(true)]);
    assert_eq!(
        resolver
            .resolve_loaded_grid_area_trigger_like_cpp(12345, area_trigger_guid(9001))
            .unwrap_err(),
        AreaTriggerLoadedGridResolveErrorLikeCpp::MissingCreateProperties {
            create_properties_id: area_trigger_id(2001),
        }
    );
}

#[test]
fn area_trigger_shape_max_search_radius_matches_cpp_shapes() {
    assert_eq!(
        area_trigger_shape_max_search_radius_like_cpp(&sphere_shape(3.0, 5.0)),
        5.0
    );

    let mut box_data = [0.0; wow_data::area_trigger_template::MAX_AREATRIGGER_ENTITY_DATA_LIKE_CPP];
    box_data[0] = 3.0;
    box_data[1] = 4.0;
    box_data[3] = 6.0;
    box_data[4] = 8.0;
    assert_eq!(
        area_trigger_shape_max_search_radius_like_cpp(&AreaTriggerShapeInfoLikeCpp {
            shape_type: 1,
            data: box_data,
            polygon_vertices: Vec::new(),
            polygon_vertices_target: Vec::new(),
        }),
        10.0
    );

    let mut disk_data =
        [0.0; wow_data::area_trigger_template::MAX_AREATRIGGER_ENTITY_DATA_LIKE_CPP];
    disk_data[1] = 12.0;
    disk_data[3] = 7.0;
    assert_eq!(
        area_trigger_shape_max_search_radius_like_cpp(&AreaTriggerShapeInfoLikeCpp {
            shape_type: 5,
            data: disk_data,
            polygon_vertices: Vec::new(),
            polygon_vertices_target: Vec::new(),
        }),
        12.0
    );

    assert_eq!(
        area_trigger_shape_max_search_radius_like_cpp(&AreaTriggerShapeInfoLikeCpp {
            shape_type: 3,
            data: [0.0; wow_data::area_trigger_template::MAX_AREATRIGGER_ENTITY_DATA_LIKE_CPP],
            polygon_vertices: vec![AreaTriggerPosition2LikeCpp { x: 3.0, y: 4.0 }],
            polygon_vertices_target: vec![AreaTriggerPosition2LikeCpp { x: 5.0, y: 12.0 }],
        }),
        13.0
    );
}
