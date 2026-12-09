use super::super::*;

pub(super) async fn load_area_trigger_templates_phase_like_cpp(
    world_db: &Arc<WorldDatabase>,
    world_safe_loc_store: &Arc<wow_data::WorldSafeLocStore>,
    curve_store: &Arc<wow_data::progression_rewards::CurveStore>,
    script_name_interner: &mut wow_data::ScriptNameInternerLikeCpp,
) -> Result<Arc<wow_data::AreaTriggerTemplateStore>> {
    let area_trigger_template_persistence =
        wow_database::MariaDbAreaTriggerTemplateCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let area_trigger_template_outcome =
        crate::area::trigger_template_catalog::load_area_trigger_template_store_like_cpp(
            &area_trigger_template_persistence,
            &world_safe_loc_store,
            |id| curve_store.get(id).is_some(),
            |name| script_name_interner.get_script_id_like_cpp(name, true),
        )
        .await
        .context("Failed to load C++ AreaTriggerDataStore template/create-properties rows")?;
    for (area_trigger_id, action_type, param) in &area_trigger_template_outcome
        .report
        .skipped_actions_invalid_action_type
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_template_actions` has invalid ActionType {} for AreaTriggerId ({},{}) and Param {}",
            action_type,
            area_trigger_id.id,
            u32::from(area_trigger_id.is_custom),
            param
        );
    }
    for (area_trigger_id, target_type, param) in &area_trigger_template_outcome
        .report
        .skipped_actions_invalid_target_type
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_template_actions` has invalid TargetType {} for AreaTriggerId ({},{}) and Param {}",
            target_type,
            area_trigger_id.id,
            u32::from(area_trigger_id.is_custom),
            param
        );
    }
    for (area_trigger_id, param) in &area_trigger_template_outcome
        .report
        .skipped_actions_invalid_teleport_world_safe_loc
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_template_actions` has invalid entry for AreaTriggerId ({},{}) with TargetType=Teleport and Param ({}) not a valid world safe loc entry",
            area_trigger_id.id,
            u32::from(area_trigger_id.is_custom),
            param
        );
    }
    for (create_properties_id, idx) in &area_trigger_template_outcome
        .report
        .invalid_partial_target_vertices
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties_polygon_vertex` has listed invalid target vertices (AreaTriggerCreatePropertiesId: ({},{}), Index: {}).",
            create_properties_id.id,
            u32::from(create_properties_id.is_custom),
            idx
        );
    }
    for (create_properties_id, area_trigger_id) in &area_trigger_template_outcome
        .report
        .skipped_create_properties_invalid_template
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties` references invalid AreaTrigger (Id: {}, IsCustom: {}) for AreaTriggerCreatePropertiesId (Id: {}, IsCustom: {})",
            area_trigger_id.id,
            u32::from(area_trigger_id.is_custom),
            create_properties_id.id,
            u32::from(create_properties_id.is_custom)
        );
    }
    for (create_properties_id, shape) in &area_trigger_template_outcome
        .report
        .skipped_create_properties_invalid_shape
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties` has listed AreaTriggerCreatePropertiesId (Id: {}, IsCustom: {}) with invalid shape {}.",
            create_properties_id.id,
            u32::from(create_properties_id.is_custom),
            shape
        );
    }
    for (area_trigger_id, create_properties_id, curve_field, curve_id) in
        &area_trigger_template_outcome
            .report
            .corrected_create_properties_invalid_curves
    {
        let curve_name = match curve_field {
            wow_data::AreaTriggerCurveFieldLikeCpp::Move => "MoveCurveId",
            wow_data::AreaTriggerCurveFieldLikeCpp::Scale => "ScaleCurveId",
            wow_data::AreaTriggerCurveFieldLikeCpp::Morph => "MorphCurveId",
            wow_data::AreaTriggerCurveFieldLikeCpp::Facing => "FacingCurveId",
        };
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties` has listed AreaTrigger (Id: {}, IsCustom: {}) for AreaTriggerCreatePropertiesId (Id: {}, IsCustom: {}) with invalid {} ({}), set to 0!",
            area_trigger_id.id,
            u32::from(area_trigger_id.is_custom),
            create_properties_id.id,
            u32::from(create_properties_id.is_custom),
            curve_name,
            curve_id
        );
    }
    for create_properties_id in &area_trigger_template_outcome
        .report
        .invalid_polygon_target_vertex_counts
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties_polygon_vertex` has invalid target vertices, either all or none vertices must have a corresponding target vertex (AreaTriggerCreatePropertiesId: (Id: {}, IsCustom: {})).",
            create_properties_id.id,
            u32::from(create_properties_id.is_custom)
        );
    }
    for create_properties_id in &area_trigger_template_outcome
        .report
        .skipped_orbit_invalid_create_properties
    {
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties_orbit` reference invalid AreaTriggerCreatePropertiesId: (Id: {}, IsCustom: {})",
            create_properties_id.id,
            u32::from(create_properties_id.is_custom)
        );
    }
    for (create_properties_id, float_field, value) in &area_trigger_template_outcome
        .report
        .corrected_orbit_invalid_floats
    {
        let float_name = match float_field {
            wow_data::AreaTriggerOrbitFloatFieldLikeCpp::Radius => "Radius",
            wow_data::AreaTriggerOrbitFloatFieldLikeCpp::BlendFromRadius => "BlendFromRadius",
            wow_data::AreaTriggerOrbitFloatFieldLikeCpp::InitialAngle => "InitialAngle",
            wow_data::AreaTriggerOrbitFloatFieldLikeCpp::ZOffset => "ZOffset",
        };
        tracing::error!(
            target: "sql.sql",
            "Table `areatrigger_create_properties_orbit` has listed areatrigger (AreaTriggerCreatePropertiesId: {}, IsCustom: {}) with invalid {} ({}), set to 0!",
            create_properties_id.id,
            u32::from(create_properties_id.is_custom),
            float_name,
            value
        );
    }
    let area_trigger_template_report = area_trigger_template_outcome.report;
    let area_trigger_template_store = Arc::new(area_trigger_template_outcome.store);
    info!(
        "Loaded {} C++ area-trigger templates, {} create properties, {} orbit infos, {} actions, {} polygon vertices ({} targets), and {} spline points from {} template rows / {} create-property rows / {} orbit rows / {} action rows / {} polygon rows / {} spline rows ({} invalid rows skipped; spawns pending)",
        area_trigger_template_report.loaded_templates,
        area_trigger_template_report.loaded_create_properties,
        area_trigger_template_report.loaded_orbit_infos,
        area_trigger_template_report.loaded_actions,
        area_trigger_template_report.loaded_polygon_vertices,
        area_trigger_template_report.loaded_polygon_target_vertices,
        area_trigger_template_report.loaded_spline_points,
        area_trigger_template_report.template_rows_seen,
        area_trigger_template_report.create_properties_rows_seen,
        area_trigger_template_report.orbit_rows_seen,
        area_trigger_template_report.action_rows_seen,
        area_trigger_template_report.polygon_vertex_rows_seen,
        area_trigger_template_report.spline_point_rows_seen,
        area_trigger_template_report
            .skipped_actions_invalid_action_type
            .len()
            + area_trigger_template_report
                .skipped_actions_invalid_target_type
                .len()
            + area_trigger_template_report
                .skipped_actions_invalid_teleport_world_safe_loc
                .len()
            + area_trigger_template_report
                .invalid_partial_target_vertices
                .len()
            + area_trigger_template_report
                .skipped_create_properties_invalid_template
                .len()
            + area_trigger_template_report
                .skipped_create_properties_invalid_shape
                .len()
            + area_trigger_template_report
                .corrected_create_properties_invalid_curves
                .len()
            + area_trigger_template_report
                .invalid_polygon_target_vertex_counts
                .len()
            + area_trigger_template_report
                .skipped_orbit_invalid_create_properties
                .len()
            + area_trigger_template_report
                .corrected_orbit_invalid_floats
                .len()
    );
    Ok(area_trigger_template_store)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_canonical_spawn_metadata_phase_like_cpp(
    world_db: &Arc<WorldDatabase>,
    game_event_persistence: &Arc<dyn wow_persistence::GameEventPersistencePortLikeCpp>,
    game_event_world_catalog: &Arc<
        dyn wow_persistence::GameEventWorldCatalogPersistencePortLikeCpp,
    >,
    map_store: &Arc<wow_data::MapStore>,
    map_difficulty_store: &Arc<wow_data::MapDifficultyStore>,
    spawn_group_store: &wow_data::SpawnGroupTemplateStore,
    creature_equipment_store: &Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
    area_trigger_template_store: &Arc<wow_data::AreaTriggerTemplateStore>,
    spell_store: &wow_data::SpellStore,
    script_name_interner: &mut wow_data::ScriptNameInternerLikeCpp,
) -> Result<spawn_store_loader::CanonicalSpawnMetadataLikeCpp> {
    let canonical_spawn_catalog: Arc<
        dyn wow_persistence::CanonicalSpawnCatalogPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        )),
    );
    let (canonical_spawn_metadata, canonical_spawn_report) =
        spawn_store_loader::load_canonical_spawn_store_like_cpp(
            canonical_spawn_catalog.as_ref(),
            game_event_persistence.as_ref(),
            game_event_world_catalog.as_ref(),
            &map_store,
            &map_difficulty_store,
            &spawn_group_store,
            creature_equipment_store.as_ref(),
            area_trigger_template_store.as_ref(),
            |spell_id| spell_store.get(spell_id as i32).is_some(),
            |name| script_name_interner.get_script_id_like_cpp(name, true),
        )
        .await
        .context("Failed to load canonical SpawnStore metadata from world DB")?;
    info!(
        "Loaded canonical SpawnStore metadata: creatures rows={} indexed={} event-managed={} empty-difficulty={} missing-map={}; formations rows={} loaded={} missing-leader={} missing-member={} duplicate-member={} pruned-missing-leader-self={}; gameobjects rows={} indexed={} event-managed={} empty-difficulty={} missing-map={}; areatriggers rows={} indexed={} empty-difficulty={} missing-map={} invalid-create-properties={} flags={} curves={} time={} orbit={} splines={} invalid-spell={}; poolmgr templates rows={} loaded={} creature-members loaded={}/{} gameobject-members loaded={}/{} pool-members loaded={}/{} relation-removals={} map-mismatches={} circular={} empty={} missing-map={} autospawn loaded={}/{} skipped-empty={} skipped-broken={} skipped-child={}; spawn-group rows={} assigned={} missing-spawn={} invalid-type={} missing-group={} map-mismatch={} duplicate={}; represented validations skipped: creature={} gameobject={} areatrigger={}",
        canonical_spawn_report.creature.rows,
        canonical_spawn_report.creature.indexed,
        canonical_spawn_report.creature.skipped_event,
        canonical_spawn_report.creature.skipped_empty_difficulties,
        canonical_spawn_report.creature.skipped_missing_map,
        canonical_spawn_report.creature_formations.rows,
        canonical_spawn_report.creature_formations.loaded,
        canonical_spawn_report
            .creature_formations
            .skipped_missing_leader,
        canonical_spawn_report
            .creature_formations
            .skipped_missing_member,
        canonical_spawn_report
            .creature_formations
            .duplicate_member_ignored,
        canonical_spawn_report
            .creature_formations
            .removed_missing_leader_self,
        canonical_spawn_report.gameobject.rows,
        canonical_spawn_report.gameobject.indexed,
        canonical_spawn_report.gameobject.skipped_event,
        canonical_spawn_report.gameobject.skipped_empty_difficulties,
        canonical_spawn_report.gameobject.skipped_missing_map,
        canonical_spawn_report.area_trigger.rows,
        canonical_spawn_report.area_trigger.indexed,
        canonical_spawn_report
            .area_trigger
            .skipped_empty_difficulties,
        canonical_spawn_report.area_trigger.skipped_missing_map,
        canonical_spawn_report
            .area_trigger
            .skipped_invalid_create_properties
            .len(),
        canonical_spawn_report
            .area_trigger
            .skipped_nonzero_create_properties_flags
            .len(),
        canonical_spawn_report
            .area_trigger
            .skipped_create_properties_curves
            .len(),
        canonical_spawn_report
            .area_trigger
            .skipped_create_properties_time_to_target
            .len(),
        canonical_spawn_report
            .area_trigger
            .skipped_create_properties_orbit
            .len(),
        canonical_spawn_report
            .area_trigger
            .skipped_create_properties_splines
            .len(),
        canonical_spawn_report
            .area_trigger
            .corrected_invalid_spell_for_visuals
            .len(),
        canonical_spawn_report.pool_mgr.template_rows,
        canonical_spawn_report.pool_mgr.templates_loaded,
        canonical_spawn_report.pool_mgr.creature_members.loaded,
        canonical_spawn_report.pool_mgr.creature_members.rows,
        canonical_spawn_report.pool_mgr.gameobject_members.loaded,
        canonical_spawn_report.pool_mgr.gameobject_members.rows,
        canonical_spawn_report.pool_mgr.pool_members.loaded,
        canonical_spawn_report.pool_mgr.pool_members.rows,
        canonical_spawn_report.pool_mgr.relation_removals,
        canonical_spawn_report.pool_mgr.map_mismatches,
        canonical_spawn_report.pool_mgr.circular_relations,
        canonical_spawn_report.pool_mgr.empty_pools,
        canonical_spawn_report.pool_mgr.missing_map_after_non_empty,
        canonical_spawn_report.pool_mgr.autospawn_loaded,
        canonical_spawn_report.pool_mgr.autospawn_rows,
        canonical_spawn_report.pool_mgr.autospawn_skipped_empty,
        canonical_spawn_report.pool_mgr.autospawn_skipped_broken,
        canonical_spawn_report.pool_mgr.autospawn_skipped_child,
        canonical_spawn_report.spawn_group_rows,
        canonical_spawn_report.spawn_group_apply.assigned,
        canonical_spawn_report.spawn_group_apply.missing_spawn,
        canonical_spawn_report.spawn_group_apply.invalid_type,
        canonical_spawn_report.spawn_group_apply.missing_group,
        canonical_spawn_report.spawn_group_apply.map_mismatch,
        canonical_spawn_report
            .spawn_group_apply
            .duplicate_spawn_group,
        canonical_spawn_report.creature.validation_skipped,
        canonical_spawn_report.gameobject.validation_skipped,
        canonical_spawn_report.area_trigger.validation_skipped,
    );
    Ok(canonical_spawn_metadata)
}
