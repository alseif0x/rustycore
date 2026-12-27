//! Loaded-grid Creature, GameObject, and AreaTrigger record builders (`#1443` S3).

use std::sync::Arc;

use tracing::{debug, warn};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;

use crate::{
    creature_addon_provenance, creature_loaded_grid, gameobject_loaded_grid, spawn_store_loader,
    trigger_loaded_grid,
};

const CREATURE_TYPE_MECHANICAL_LIKE_CPP: u32 = 9;
const CREATURE_TYPE_FLAG_BOSS_MOB_LIKE_CPP: u32 = 0x0001_0000;

pub type InitDbPhaseShiftFnLikeCpp = fn(
    &mut wow_entities::PhaseShift,
    &wow_data::PhaseStore,
    &wow_data::PhaseGroupStore,
    u8,
    u16,
    u32,
);

#[derive(Clone)]
pub struct LoadedGridPhaseStores {
    pub phases: Arc<wow_data::PhaseStore>,
    pub groups: Arc<wow_data::PhaseGroupStore>,
}

impl Default for LoadedGridPhaseStores {
    fn default() -> Self {
        let phases = Arc::new(wow_data::PhaseStore::from_entries([]));
        let groups = Arc::new(wow_data::PhaseGroupStore::from_entries(&phases, []));
        Self { phases, groups }
    }
}

#[derive(Clone)]
pub struct LoadedGridCreatureRespawnCachesLikeCpp {
    pub realm_id: u16,
    pub phase_stores: LoadedGridPhaseStores,
    pub template_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    pub sparring_store: Arc<wow_data::CreatureTemplateSparringStoreLikeCpp>,
    pub difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
    pub base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
    pub chr_classes_store: Arc<wow_data::character_progression::ChrClassesStore>,
    pub power_type_store: Arc<wow_data::character_progression::PowerTypeStore>,
    pub health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
    pub display_store: Arc<wow_data::CreatureDisplayInfoStore>,
    pub model_store: Arc<wow_data::CreatureModelDataStore>,
    pub model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    pub creature_equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
    pub creature_addon_store: Arc<wow_data::CreatureAddonStoreLikeCpp>,
    pub spell_x_spell_visual_store: Arc<wow_data::SpellXSpellVisualStore>,
    pub vehicle_store: Arc<wow_data::VehicleStore>,
    pub vehicle_seat_store: Arc<wow_data::VehicleSeatStore>,
    pub vehicle_accessory_store: Arc<wow_data::VehicleAccessoryStoreLikeCpp>,
    pub gameobject_template_store: Arc<wow_data::GameObjectTemplateLifecycleStoreLikeCpp>,
    pub gameobject_override_store: Arc<wow_data::GameObjectOverrideLifecycleStoreLikeCpp>,
}

fn initialize_loaded_grid_spawn_phase(
    records: &mut wow_map::map::LoadedGridRespawnRecordsLikeCpp,
    spawn: &wow_map::SpawnData,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<()> {
    let Ok(phase_id) = u16::try_from(spawn.phase_id) else {
        warn!(
            spawn_id = spawn.spawn_id,
            phase_id = spawn.phase_id,
            "Loaded-grid spawn phase exceeds the supported phase ID range"
        );
        return None;
    };
    init_phase_shift(
        records.primary_record.object_mut().phase_shift_mut(),
        &caches.phase_stores.phases,
        &caches.phase_stores.groups,
        spawn.phase_use_flags,
        phase_id,
        spawn.phase_group,
    );
    Some(())
}

pub struct MapCreatureModelSelectionRandomLikeCpp<'a, Terrain, Lifecycle>
where
    Terrain: wow_map::TerrainGridLoader,
    Lifecycle: wow_map::GridLifecycle,
{
    map: &'a mut wow_map::Map<Terrain, Lifecycle>,
}

impl<Terrain, Lifecycle> wow_data::CreatureModelSelectionRandomLikeCpp
    for MapCreatureModelSelectionRandomLikeCpp<'_, Terrain, Lifecycle>
where
    Terrain: wow_map::TerrainGridLoader,
    Lifecycle: wow_map::GridLifecycle,
{
    fn weighted_model_roll_like_cpp(&mut self, total_weight: f32) -> f32 {
        self.map.frand_exclusive_like_cpp(0.0, total_weight)
    }

    fn other_gender_roll_zero_like_cpp(&mut self) -> bool {
        self.map.urand_inclusive_like_cpp(0, 1) == 0
    }
}

impl<Terrain, Lifecycle> creature_loaded_grid::LoadedGridCreatureRandomSourceLikeCpp
    for MapCreatureModelSelectionRandomLikeCpp<'_, Terrain, Lifecycle>
where
    Terrain: wow_map::TerrainGridLoader,
    Lifecycle: wow_map::GridLifecycle,
{
    fn select_creature_level_like_cpp(&mut self, min_level: u8, max_level: u8) -> u8 {
        self.map
            .select_creature_level_like_cpp(min_level, max_level)
    }
}

pub fn build_loaded_grid_creature_respawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    let Some(respawn_time) = map
        .get_respawn_info_like_cpp(object_type, spawn_id)
        .map(|info| info.respawn_time)
    else {
        debug!(
            spawn_id,
            respawn_type = object_type as u8,
            "C++ loaded-grid Creature DoRespawn blocked: missing map-owned respawn timer before LoadFromDB"
        );
        return None;
    };
    build_loaded_grid_creature_record_with_respawn_time_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        caches,
        respawn_time,
        init_phase_shift,
    )
}

pub fn build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    build_loaded_grid_creature_record_with_respawn_time_like_cpp(
        map,
        object_type,
        spawn_id,
        canonical_spawn_metadata,
        caches,
        0,
        init_phase_shift,
    )
}

pub fn build_loaded_grid_creature_record_with_respawn_time_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    respawn_time: i64,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    if object_type != wow_map::SpawnObjectType::Creature {
        return None;
    }

    let Some(spawn) = canonical_spawn_metadata
        .spawn_store()
        .spawn_data(object_type, spawn_id)
    else {
        debug!(
            respawn_type = object_type as u8,
            spawn_id, "C++ loaded-grid Creature DoRespawn blocked: missing canonical SpawnData"
        );
        return None;
    };
    let Some(runtime_row) = canonical_spawn_metadata.creature_runtime_row_like_cpp(spawn_id) else {
        debug!(
            spawn_id,
            entry = spawn.id,
            "C++ loaded-grid Creature DoRespawn blocked: missing DB-backed creature runtime row"
        );
        return None;
    };
    let Ok(map_id) = u16::try_from(map.map_id()) else {
        warn!(
            map_id = map.map_id(),
            spawn_id,
            entry = spawn.id,
            "C++ loaded-grid Creature DoRespawn blocked: map id does not fit ObjectGuid world-object map field"
        );
        return None;
    };
    let difficulty_id = map.spawn_mode();
    let instance_id = map.instance_id();
    let formation_info = canonical_spawn_metadata
        .creature_formation_info_like_cpp(spawn_id)
        .copied();
    let mut random = MapCreatureModelSelectionRandomLikeCpp { map };
    let inputs =
        creature_loaded_grid::build_loaded_grid_creature_inputs_with_power_stores_from_db_like_cpp(
            spawn,
            runtime_row,
            caches.template_store.as_ref(),
            caches.difficulty_store.as_ref(),
            caches.base_stats_store.as_ref(),
            &caches.health_rates,
            caches.display_store.as_ref(),
            caches.model_store.as_ref(),
            caches.model_info_store.as_ref(),
            Some(caches.creature_equipment_store.as_ref()),
            caches.creature_addon_store.as_ref(),
            Some(caches.chr_classes_store.as_ref()),
            Some(caches.power_type_store.as_ref()),
            difficulty_id,
            instance_id,
            respawn_time,
            true,
            formation_info,
            &mut random,
        );
    let (template, resolved_spawn, runtime_selection) = match inputs {
        Ok(inputs) => inputs,
        Err(error) => {
            debug!(
                ?error,
                spawn_id,
                entry = spawn.id,
                "C++ loaded-grid Creature DoRespawn blocked: failed to compose DB-backed LoadFromDB inputs"
            );
            return None;
        }
    };

    let low = match map.generate_low_guid_like_cpp(HighGuid::Creature) {
        Ok(low) => low,
        Err(error) => {
            debug!(
                ?error,
                spawn_id,
                entry = spawn.id,
                "C++ loaded-grid Creature DoRespawn blocked: map-owned Creature low-guid generation failed"
            );
            return None;
        }
    };
    let mut template = template;
    creature_addon_provenance::resolve_addon_visuals_like_cpp(
        template.addon.as_mut(),
        caches.spell_x_spell_visual_store.as_ref(),
        difficulty_id,
    );
    template.sparring_health_pct = caches
        .sparring_store
        .values_for_entry_like_cpp(template.entry)
        .and_then(|values| {
            if values.is_empty() {
                None
            } else {
                let max = u32::try_from(values.len().saturating_sub(1)).unwrap_or(0);
                let index = map.urand_inclusive_like_cpp(0, max) as usize;
                values.get(index).copied()
            }
        });
    if let Some(vehicle_id) = template.vehicle_id {
        if let Some(vehicle_entry) = caches.vehicle_store.get(vehicle_id) {
            template.vehicle_kit_create_input = Some(wow_entities::VehicleKitCreateInputLikeCpp {
                vehicle_id,
                creature_entry: template.entry,
                loading: true,
                seat_defs: caches
                    .vehicle_seat_store
                    .seat_defs_for_vehicle_like_cpp(vehicle_entry),
            });
            template.add_to_world_vehicle_reset_context =
                Some(wow_entities::CreatureAddToWorldVehicleResetContextLikeCpp {
                    is_mechanical_creature: template.creature_type
                        == CREATURE_TYPE_MECHANICAL_LIKE_CPP,
                    is_world_boss: template.type_flags & CREATURE_TYPE_FLAG_BOSS_MOB_LIKE_CPP != 0,
                    accessories: caches
                        .vehicle_accessory_store
                        .accessories_for_vehicle_like_cpp(Some(spawn_id), template.entry)
                        .map(ToOwned::to_owned)
                        .unwrap_or_default(),
                });
        }
    }

    let map_object_high = if template.vehicle_id.is_some() {
        HighGuid::Vehicle
    } else {
        HighGuid::Creature
    };
    let map_object_guid = match map_object_high {
        HighGuid::Vehicle => {
            ObjectGuid::create_vehicle_like_cpp(caches.realm_id, map_id, template.entry, low)
        }
        HighGuid::Creature => {
            ObjectGuid::create_creature_like_cpp(caches.realm_id, map_id, template.entry, low)
        }
        _ => unreachable!("loaded-grid creature records only create Creature or Vehicle GUIDs"),
    };
    let resolver = creature_loaded_grid::CreatureLoadedGridLifecycleResolverLikeCpp::new(
        [template],
        [resolved_spawn],
        [(spawn.id, runtime_selection)],
    );
    let mut records = creature_addon_provenance::settle_resolved_loaded_grid_creature_like_cpp(
        map,
        resolver.resolve_loaded_grid_creature_like_cpp(spawn_id, map_object_guid),
        spawn_id,
        spawn.id,
        map_object_guid,
    )?;
    initialize_loaded_grid_spawn_phase(&mut records, spawn, caches, init_phase_shift)?;
    Some(records)
}

pub fn build_loaded_grid_gameobject_respawn_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    if object_type != wow_map::SpawnObjectType::GameObject {
        return None;
    }

    let Some(spawn) = canonical_spawn_metadata
        .spawn_store()
        .spawn_data(object_type, spawn_id)
    else {
        debug!(
            respawn_type = object_type as u8,
            spawn_id, "C++ loaded-grid GameObject DoRespawn blocked: missing canonical SpawnData"
        );
        return None;
    };
    let Some(runtime_row) = canonical_spawn_metadata.gameobject_runtime_row_like_cpp(spawn_id)
    else {
        debug!(
            spawn_id,
            entry = spawn.id,
            "C++ loaded-grid GameObject DoRespawn blocked: missing DB-backed gameobject runtime row"
        );
        return None;
    };
    // C++ `Map::ProcessRespawns` erases the due map-owned respawn timer before
    // `DoRespawn -> GameObject::LoadFromDB(addToMap=true)`. Therefore
    // `GetMap()->GetGORespawnTime(m_spawnId)` observes no timer and the newly
    // respawned object's effective `m_respawnTime` is 0.
    let inputs = gameobject_loaded_grid::build_loaded_grid_gameobject_inputs_from_db_like_cpp(
        spawn,
        runtime_row,
        caches.gameobject_template_store.as_ref(),
        caches.gameobject_override_store.as_ref(),
        map.instance_id(),
        0,
        true,
    );
    let (template, resolved_spawn) = match inputs {
        Ok(inputs) => inputs,
        Err(error) => {
            debug!(
                ?error,
                spawn_id,
                entry = spawn.id,
                "C++ loaded-grid GameObject DoRespawn blocked: failed to compose DB-backed LoadFromDB inputs"
            );
            return None;
        }
    };

    let map_object_guid = if template.go_type == wow_entities::GAMEOBJECT_TYPE_TRANSPORT {
        let low = match map.generate_low_guid_like_cpp(HighGuid::Transport) {
            Ok(low) => low,
            Err(error) => {
                debug!(
                    ?error,
                    spawn_id,
                    entry = spawn.id,
                    "C++ loaded-grid GameObject DoRespawn blocked: map-owned Transport low-guid generation failed"
                );
                return None;
            }
        };
        ObjectGuid::create_transport(HighGuid::Transport, low)
    } else {
        let Ok(map_id) = u16::try_from(map.map_id()) else {
            warn!(
                map_id = map.map_id(),
                spawn_id,
                entry = spawn.id,
                "C++ loaded-grid GameObject DoRespawn blocked: map id does not fit ObjectGuid world-object map field"
            );
            return None;
        };
        let low = match map.generate_low_guid_like_cpp(HighGuid::GameObject) {
            Ok(low) => low,
            Err(error) => {
                debug!(
                    ?error,
                    spawn_id,
                    entry = spawn.id,
                    "C++ loaded-grid GameObject DoRespawn blocked: map-owned GameObject low-guid generation failed"
                );
                return None;
            }
        };
        ObjectGuid::create_gameobject_like_cpp(caches.realm_id, map_id, template.entry, low)
    };
    let mut linked_trap_guid = None;
    let mut resolver_templates = vec![template.clone()];
    let linked_entry = wow_entities::GameObjectTemplateData::new(template.go_type, template.data)
        .get_linked_gameobject_entry_like_cpp();
    if linked_entry != 0 && template.go_type != wow_entities::GAMEOBJECT_TYPE_TRANSPORT {
        if let Some(linked_template_record) = caches.gameobject_template_store.get(linked_entry) {
            let linked_template =
                match gameobject_loaded_grid::resolved_template_from_lifecycle_record_like_cpp(
                    linked_template_record,
                    None,
                ) {
                    Ok(linked_template)
                        if linked_template.go_type != wow_entities::GAMEOBJECT_TYPE_TRANSPORT =>
                    {
                        Some(linked_template)
                    }
                    Ok(_) => {
                        debug!(
                            spawn_id,
                            entry = spawn.id,
                            linked_entry,
                            "C++ loaded-grid GameObject linked trap skipped: linked transport template not represented by this seam"
                        );
                        None
                    }
                    Err(error) => {
                        debug!(
                            ?error,
                            spawn_id,
                            entry = spawn.id,
                            linked_entry,
                            "C++ loaded-grid GameObject linked trap skipped: linked template rejected"
                        );
                        None
                    }
                };
            if let Some(linked_template) = linked_template {
                let Ok(map_id) = u16::try_from(map.map_id()) else {
                    warn!(
                        map_id = map.map_id(),
                        spawn_id,
                        entry = spawn.id,
                        linked_entry,
                        "C++ loaded-grid GameObject linked trap skipped: map id does not fit ObjectGuid world-object map field"
                    );
                    let resolver =
                        gameobject_loaded_grid::GameObjectLoadedGridLifecycleResolverLikeCpp::new(
                            resolver_templates,
                            [resolved_spawn],
                        );
                    return match resolver
                        .resolve_loaded_grid_gameobject_like_cpp(spawn_id, map_object_guid)
                    {
                        Ok(resolved) => resolved.map_object_record.and_then(|primary_record| {
                            let mut records = wow_map::map::LoadedGridRespawnRecordsLikeCpp {
                                pre_add_records: resolved.pre_add_records,
                                primary_record,
                            };
                            initialize_loaded_grid_spawn_phase(
                                &mut records,
                                spawn,
                                caches,
                                init_phase_shift,
                            )?;
                            Some(records)
                        }),
                        Err(error) => {
                            debug!(
                                ?error,
                                spawn_id,
                                entry = spawn.id,
                                guid = ?map_object_guid,
                                "C++ loaded-grid GameObject DoRespawn blocked: resolver rejected loaded GameObject record"
                            );
                            None
                        }
                    };
                };
                let trap_low = match map.generate_low_guid_like_cpp(HighGuid::GameObject) {
                    Ok(low) => Some(low),
                    Err(error) => {
                        debug!(
                            ?error,
                            spawn_id,
                            entry = spawn.id,
                            linked_entry,
                            "C++ loaded-grid GameObject linked trap skipped: map-owned GameObject low-guid generation failed"
                        );
                        None
                    }
                };
                if let Some(trap_low) = trap_low {
                    linked_trap_guid = Some(ObjectGuid::create_gameobject_like_cpp(
                        caches.realm_id,
                        map_id,
                        linked_entry,
                        trap_low,
                    ));
                    resolver_templates.push(linked_template);
                }
            }
        } else {
            debug!(
                spawn_id,
                entry = spawn.id,
                linked_entry,
                "C++ loaded-grid GameObject linked trap skipped: missing linked trap template"
            );
        }
    }
    let resolver = gameobject_loaded_grid::GameObjectLoadedGridLifecycleResolverLikeCpp::new(
        resolver_templates,
        [resolved_spawn],
    );
    match resolver.resolve_loaded_grid_gameobject_with_linked_trap_like_cpp(
        spawn_id,
        map_object_guid,
        linked_trap_guid,
    ) {
        Ok(resolved) => resolved.map_object_record.and_then(|primary_record| {
            let mut records = wow_map::map::LoadedGridRespawnRecordsLikeCpp {
                pre_add_records: resolved.pre_add_records,
                primary_record,
            };
            initialize_loaded_grid_spawn_phase(&mut records, spawn, caches, init_phase_shift)?;
            Some(records)
        }),
        Err(error) => {
            debug!(
                ?error,
                spawn_id,
                entry = spawn.id,
                guid = ?map_object_guid,
                "C++ loaded-grid GameObject DoRespawn blocked: resolver rejected loaded GameObject record"
            );
            None
        }
    }
}

#[allow(dead_code)]
pub fn build_loaded_grid_area_trigger_record_like_cpp(
    map: &mut wow_map::Map,
    object_type: wow_map::SpawnObjectType,
    spawn_id: wow_map::SpawnId,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    area_trigger_template_store: &wow_data::AreaTriggerTemplateStore,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> Option<wow_map::map::LoadedGridRespawnRecordsLikeCpp> {
    if object_type != wow_map::SpawnObjectType::AreaTrigger {
        return None;
    }

    let Some(spawn) = canonical_spawn_metadata
        .spawn_store()
        .spawn_data(object_type, spawn_id)
    else {
        debug!(
            respawn_type = object_type as u8,
            spawn_id, "C++ loaded-grid AreaTrigger load blocked: missing canonical SpawnData"
        );
        return None;
    };
    let Some(runtime_row) = canonical_spawn_metadata.area_trigger_runtime_row_like_cpp(spawn_id)
    else {
        debug!(
            spawn_id,
            create_properties_id = spawn.id,
            "C++ loaded-grid AreaTrigger load blocked: missing DB-backed area trigger runtime row"
        );
        return None;
    };
    let Some(create_properties) = area_trigger_template_store
        .get_create_properties_like_cpp(runtime_row.create_properties_id)
    else {
        debug!(
            spawn_id,
            create_properties_id = runtime_row.create_properties_id.id,
            "C++ loaded-grid AreaTrigger load blocked: missing create-properties row"
        );
        return None;
    };
    let template = create_properties
        .template_id
        .and_then(|template_id| area_trigger_template_store.get_template_like_cpp(template_id));

    match trigger_loaded_grid::build_loaded_grid_area_trigger_record_from_spawn_data_like_cpp(
        map,
        caches.realm_id,
        spawn,
        runtime_row,
        create_properties,
        template,
        0,
    ) {
        Ok(mut records) => {
            if spawn.phase_use_flags != 0 || spawn.phase_id != 0 || spawn.phase_group != 0 {
                initialize_loaded_grid_spawn_phase(&mut records, spawn, caches, init_phase_shift)?;
            }
            Some(records)
        }
        Err(error) => {
            debug!(
                ?error,
                spawn_id,
                create_properties_id = runtime_row.create_properties_id.id,
                "C++ loaded-grid AreaTrigger load blocked: failed to compose DB-backed LoadFromDB record"
            );
            None
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadedGridAreaTriggerLoadSummaryLikeCpp {
    pub maps_evaluated: usize,
    pub loaded_grids_evaluated: usize,
    pub grid_not_loaded: usize,
    pub metadata_entries: usize,
    pub skipped_already_loaded: usize,
    pub skipped_should_not_spawn: usize,
    pub stale_index_entries: usize,
    pub skipped_difficulty_mismatch: usize,
    pub load_record_missing: usize,
    pub pre_add_records_added: usize,
    pub loaded_grid_primary_records: usize,
    pub loaded_area_trigger_guids: Vec<ObjectGuid>,
    pub add_to_map_errors: usize,
}

impl LoadedGridAreaTriggerLoadSummaryLikeCpp {
    pub fn accumulate(&mut self, grid: &wow_map::map::LoadedGridAreaTriggerRecordsSummaryLikeCpp) {
        self.grid_not_loaded += usize::from(grid.grid_not_loaded);
        self.metadata_entries += grid.metadata_entries;
        self.skipped_already_loaded += grid.skipped_already_loaded;
        self.skipped_should_not_spawn += grid.skipped_should_not_spawn;
        self.stale_index_entries += grid.stale_index_entries;
        self.skipped_difficulty_mismatch += grid.skipped_difficulty_mismatch;
        self.load_record_missing += grid.load_record_missing;
        self.pre_add_records_added += grid.pre_add_records_added;
        self.loaded_grid_primary_records += grid.loaded_grid_primary_records.len();
        self.loaded_area_trigger_guids.extend(
            grid.loaded_grid_primary_records
                .iter()
                .map(|record| record.object().guid()),
        );
        self.add_to_map_errors += grid.add_to_map_errors;
    }
}

#[allow(dead_code)]
pub fn load_loaded_grid_area_triggers_like_cpp(
    manager: &mut wow_map::MapManager,
    canonical_spawn_metadata: &spawn_store_loader::CanonicalSpawnMetadataLikeCpp,
    area_trigger_template_store: &wow_data::AreaTriggerTemplateStore,
    caches: &LoadedGridCreatureRespawnCachesLikeCpp,
    init_phase_shift: InitDbPhaseShiftFnLikeCpp,
) -> LoadedGridAreaTriggerLoadSummaryLikeCpp {
    let mut summary = LoadedGridAreaTriggerLoadSummaryLikeCpp::default();
    manager.do_for_all_maps_mut(|managed_map| {
        summary.maps_evaluated += 1;
        let loaded_grid_coords = managed_map.map().loaded_grid_coords_like_cpp();
        summary.loaded_grids_evaluated += loaded_grid_coords.len();
        for coord in loaded_grid_coords {
            let grid_summary = managed_map
                .map_mut()
                .load_loaded_grid_area_trigger_records_like_cpp(
                    coord,
                    canonical_spawn_metadata.spawn_store(),
                    |map, object_type, spawn_id| {
                        build_loaded_grid_area_trigger_record_like_cpp(
                            map,
                            object_type,
                            spawn_id,
                            canonical_spawn_metadata,
                            area_trigger_template_store,
                            caches,
                            init_phase_shift,
                        )
                    },
                );
            summary.accumulate(&grid_summary);
        }
    });
    summary
}
