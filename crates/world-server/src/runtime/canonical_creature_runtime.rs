// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! #1263 F6-8D3b-1: the canonical map creature runtime.
//! Drives admitted canonical creatures in C++ `Map::Update` order and delivers
//! deferred combat, lifecycle, movement, spell, melee, and `creature_text` output.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// Counters a test or an operator can read without touching a map.
#[derive(Debug, Default)]
pub(crate) struct CanonicalCreatureRuntimeProbeLikeCpp {
    /// Ticks the executor ran for an admitted transition.
    pub(crate) executed_ticks: AtomicU64,
    /// Ticks the admission fence or the lease refused.
    pub(crate) refused_ticks: AtomicU64,
    /// The summed `Unit::Update` clock advancement over every creature.
    pub(crate) clock_advanced_ms: AtomicU64,
}

/// What the canonical creature runtime keeps across ticks: its configuration,
/// the shared terrain, the single-owner lease and the per-map player melee
/// accumulator the loop task owns.
pub(crate) struct CanonicalCreatureRuntimeLikeCpp {
    waypoint_paths: spawn_store_loader::WaypointPathStoreLikeCpp,
    pub(crate) mmap_config: MMapRuntimeConfigLikeCpp,
    pub(crate) mmap_pathfinder: Option<Arc<WorldMMapPathfinderWorkerLikeCpp>>,
    pub(crate) aggro_config: wow_world::session::CreatureAggroConfigLikeCpp,
    pub(crate) group_registry: Option<Arc<wow_social::group::GroupRegistry>>,
    /// The file-backed terrain heights the movement and lifecycle phases read.
    pub(crate) terrain: Option<Arc<wow_world::terrain::LiveTerrainHeights>>,
    pub(crate) lease: wow_world::session::SharedCreatureExecutionLeaseLikeCpp,
    pub(crate) player_melee_phase_state: wow_world::session::PlayerMeleePhaseStateLikeCpp,
    pub(crate) creature_texts: Option<Arc<wow_world::session::CreatureTextCatalogsLikeCpp>>,
    pub(crate) instance_lock_persistence:
        Option<Arc<dyn wow_persistence::InstanceLockPersistencePortLikeCpp>>,
    pub(crate) probe: Arc<CanonicalCreatureRuntimeProbeLikeCpp>,
}

/// The registry snapshots one tick reads, taken before any map guard.
pub(crate) struct CanonicalCreatureTickInputsLikeCpp {
    attackers: Vec<wow_world::session::PlayerMeleeAttackerSnapshotLikeCpp>,
    aggro_candidates: Vec<wow_world::session::CreatureAggroCandidateLikeCpp>,
    chase_targets:
        std::collections::HashMap<(u16, u32, ObjectGuid), wow_world::ChaseTargetSnapshotLikeCpp>,
    terrain: Option<Arc<wow_world::terrain::LiveTerrainHeights>>,
}

impl CanonicalCreatureRuntimeLikeCpp {
    /// Run the admitted combat future outside every Map/spawn/respawn guard.
    /// Required native Player callbacks return through the existing phase rail.
    pub(crate) async fn run_with_native_death(
        &mut self,
        manager: &SharedCanonicalMapManager,
        plan: &wow_map::MapTickPlanLikeCpp,
        coordinator_id: u64,
        tick_epoch: u64,
        registry: &PlayerRegistry,
        ack_timeout: Duration,
        inputs: &CanonicalCreatureTickInputsLikeCpp,
        map_store: &wow_data::MapStore,
        now: Instant,
        respawn_db_writer_tx: &RespawnDbWriterSenderLikeCpp,
        respawn_db_mutation_order: &SharedRespawnDbMutationOrderLikeCpp,
    ) -> Result<
        wow_world::session::AdmittedCreatureCombatPhasesOutcomeLikeCpp,
        wow_world::session::NativePlayerDeathFailure,
    > {
        let admission = {
            let manager = manager
                .lock()
                .map_err(|_| "Creature admission Map lock is unavailable")?;
            let mut objects = Vec::new();
            for participant in plan.updated_maps_like_cpp() {
                let key = participant.key;
                let Some(map) = manager.find_map(key.map_id, key.instance_id) else {
                    continue;
                };
                let map = map.map();
                objects.extend(
                    map.object_update_plan_for_current_tick_like_cpp(plan.effective_diff_ms())
                        .update_guids
                        .into_iter()
                        .filter(|guid| map.get_typed_creature(*guid).is_some())
                        .map(|guid| (key, guid)),
                );
            }
            wow_world::session::capture_admitted_creature_execution_on_manager_like_cpp(
                &manager,
                coordinator_id,
                plan.epoch_like_cpp(),
                plan.effective_diff_ms(),
                plan.updated_maps_like_cpp()
                    .iter()
                    .map(|map| (map.key, map.incarnation)),
                objects,
            )
        };
        let mut finish = |pending| -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<(), wow_world::session::NativePlayerDeathFailure>,
                    > + Send
                    + '_,
            >,
        > {
            Box::pin(super::native_player_death::run_map_player_combat_call(
                pending,
                manager,
                registry,
                coordinator_id,
                tick_epoch,
                plan.epoch_like_cpp(),
                plan.effective_diff_ms(),
                ack_timeout,
            ))
        };
        let mut submit_respawns =
            |mutations: &mut Vec<wow_persistence::RespawnPersistenceMutationLikeCpp>| {
                let _order = respawn_db_mutation_order
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                submit_creature_lifecycle_respawn_db_mutations_like_cpp(
                    mutations,
                    respawn_db_writer_tx,
                );
            };
        let outcome = wow_world::session::run_admitted_creature_combat_phases_with_native_death(
            &admission,
            manager,
            &self.lease,
            wow_world::session::AdmittedCreatureCombatPhaseInputsLikeCpp {
                player_melee_attackers: &inputs.attackers,
                player_melee_phase_state: &mut self.player_melee_phase_state,
                aggro_candidates: &inputs.aggro_candidates,
                terrain: inputs.terrain.as_deref(),
                resolve_waypoint_path: &|id| self.waypoint_paths.get(id).cloned(),
                mmap_config: &self.mmap_config,
                mmap_pathfinder: self.mmap_pathfinder.as_deref(),
                chase_targets: &inputs.chase_targets,
                config: &self.aggro_config,
                map_store,
                now,
                record_creature_module_events: false,
            },
            &mut finish,
            &mut submit_respawns,
            self.instance_lock_persistence.as_deref(),
        )
        .await?;
        if outcome.executed_like_cpp() {
            self.probe.executed_ticks.fetch_add(1, Ordering::Relaxed);
            self.probe
                .clock_advanced_ms
                .fetch_add(outcome.clock_advanced_ms, Ordering::Relaxed);
        } else {
            self.probe.refused_ticks.fetch_add(1, Ordering::Relaxed);
        }
        Ok(outcome)
    }

    #[must_use]
    pub(crate) fn new_like_cpp(
        waypoint_paths: spawn_store_loader::WaypointPathStoreLikeCpp,
        mmap_config: MMapRuntimeConfigLikeCpp,
        mmap_pathfinder: Option<Arc<WorldMMapPathfinderWorkerLikeCpp>>,
        aggro_config: wow_world::session::CreatureAggroConfigLikeCpp,
        group_registry: Option<Arc<wow_social::group::GroupRegistry>>,
        terrain: Option<Arc<wow_world::terrain::LiveTerrainHeights>>,
    ) -> Self {
        if let Some(live_terrain) = terrain.as_ref() {
            wow_world_core::terrain::register_live_terrain_heights_like_cpp(Arc::clone(
                live_terrain,
            ));
        }
        Self {
            waypoint_paths,
            mmap_config,
            mmap_pathfinder,
            aggro_config,
            group_registry,
            terrain,
            lease: Arc::new(Mutex::new(
                wow_world::session::CreatureExecutionLeaseLikeCpp::new(),
            )),
            player_melee_phase_state: wow_world::session::PlayerMeleePhaseStateLikeCpp::default(),
            creature_texts: None,
            instance_lock_persistence: None,
            probe: Arc::new(CanonicalCreatureRuntimeProbeLikeCpp::default()),
        }
    }

    pub(crate) fn with_creature_texts_like_cpp(
        mut self,
        texts: Arc<wow_world::session::CreatureTextCatalogsLikeCpp>,
        instance_lock_persistence: Option<
            Arc<dyn wow_persistence::InstanceLockPersistencePortLikeCpp>,
        >,
    ) -> Self {
        wow_world::session::register_live_creature_text_catalogs_like_cpp(Arc::clone(&texts));
        self.creature_texts = Some(texts);
        self.instance_lock_persistence = instance_lock_persistence;
        self
    }

    pub(crate) async fn load_creature_texts_like_cpp(
        world_db: &wow_database::WorldDatabase,
        data_dir: &str,
        locale: &str,
        emotes: &wow_data::EmotesStore,
        say: f32,
        yell: f32,
        emote: f32,
        realm_id: u32,
        spell_store: Arc<wow_data::SpellStore>,
        equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
        criteria_tree_catalog: Option<Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>>,
        phase_store: Arc<wow_data::PhaseStore>,
        phase_group_store: Arc<wow_data::PhaseGroupStore>,
        waypoint_paths: Arc<std::collections::BTreeMap<u32, wow_movement::WaypointPath>>,
        spawn_caches: &crate::runtime::map::LoadedGridCreatureRespawnCachesLikeCpp,
        spawn_metadata: crate::SharedCanonicalSpawnMetadataLikeCpp,
        scene_template_store: Arc<wow_data::SceneTemplateStoreLikeCpp>,
        scene_script_package_store: Arc<wow_data::Db2IdStore>,
        gameobject_template_store: &wow_data::WorldIdStore,
        map_store: Arc<wow_data::MapStore>,
        area_table_store: Arc<wow_data::AreaTableStore>,
        quest_store: Arc<wow_data::quest::QuestStore>,
        item_store: Arc<wow_data::ItemStore>,
        item_stats_store: Arc<wow_data::ItemStatsStore>,
        taxi_network_catalog: Arc<wow_data::TaxiNetworkCatalogLikeCpp>,
        spell_x_spell_visual_store: Arc<wow_data::SpellXSpellVisualStore>,
        difficulty_store: Arc<wow_data::DifficultyStore>,
        spell_duration_store: Arc<wow_data::SpellDurationStore>,
        condition_store: Arc<wow_data::ConditionEntriesByTypeStore>,
        player_condition_store: Arc<wow_data::PlayerConditionStore>,
        faction_store: Arc<wow_data::progression_rewards::FactionStore>,
        battle_pet_registry: Arc<
            wow_world_core::battle_pet_account::BattlePetAccountRegistryLikeCpp,
        >,
        server_expansion: u8,
        boss_hook_config: wow_world::session::BossEncounterPostLifecycleConfigLikeCpp,
    ) -> Arc<wow_world::session::CreatureTextCatalogsLikeCpp> {
        let bct = wow_data::BroadcastTextStore::load(data_dir, locale)
            .ok()
            .map(Arc::new);
        let bct_locales = Arc::new(
            wow_data::BroadcastTextLocaleStoreLikeCpp::load_from_data_dir_like_cpp(
                data_dir, locale,
            ),
        );
        let (rows, locs) = wow_database::world::load_creature_text_rows_like_cpp(world_db)
            .await
            .unwrap_or_default();
        let texts = Arc::new(wow_data::CreatureTextStoreLikeCpp::from_rows_like_cpp(
            rows.into_iter()
                .map(|r| wow_data::CreatureTextEntryLikeCpp {
                    creature_id: r.creature_id,
                    group_id: r.group_id,
                    id: r.id,
                    text: r.text,
                    chat_type: wow_constants::ChatMsg::from_u8_like_cpp(r.chat_type)
                        .unwrap_or(wow_constants::ChatMsg::Say),
                    language: u32::from(r.language.max(0) as u8),
                    probability: r.probability,
                    emote: r.emote,
                    duration: r.duration,
                    sound: r.sound,
                    sound_play_type: wow_data::SoundKitPlayTypeLikeCpp::from_u8_like_cpp(
                        r.sound_play_type,
                    )
                    .unwrap_or_default(),
                    broadcast_text_id: r.broadcast_text_id.max(0) as u32,
                    text_range: wow_data::CreatureTextRangeLikeCpp::from_u8_like_cpp(r.text_range)
                        .unwrap_or_default(),
                }),
            locs.into_iter()
                .map(|l| (l.creature_id, l.group_id, l.id, l.locale, l.text)),
            bct.as_deref(),
            Some(emotes),
        ));
        let smart_rows = wow_database::world::load_smart_script_rows_like_cpp(world_db)
            .await
            .unwrap_or_default();
        let smart_store = Arc::new(wow_world::session::SmartScriptStore::from_rows(
            smart_rows
                .into_iter()
                .filter_map(|r| {
                    wow_world::session::SmartScriptHolder::from_raw_columns(
                        r.entry_or_guid,
                        r.source_type,
                        r.id,
                        r.link,
                        r.difficulties,
                        r.event_type,
                        r.event_phase_mask,
                        r.event_chance,
                        r.event_flags,
                        r.event_params,
                        r.event_param_string,
                        r.action_type,
                        r.action_params,
                        r.target_type,
                        r.target_params,
                        r.target_x,
                        r.target_y,
                        r.target_z,
                        r.target_o,
                    )
                })
                .collect(),
        ));
        wow_world_core::session::global_scene_script_registry_like_cpp()
            .set_smart_scripts_like_cpp(Some(Arc::clone(&smart_store)));
        let summon_group_store = Arc::new(
            wow_data::CreatureSummonGroupStoreLikeCpp::from_rows_like_cpp(
                wow_database::world::load_creature_summon_group_rows_like_cpp(world_db)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|r| wow_data::CreatureSummonGroupRowLikeCpp {
                        summoner_id: r.summoner_id,
                        summoner_type: r.summoner_type,
                        group_id: r.group_id,
                        entry: r.entry,
                        position_x: r.position_x,
                        position_y: r.position_y,
                        position_z: r.position_z,
                        orientation: r.orientation,
                        summon_type: r.summon_type,
                        summon_time_ms: r.summon_time_ms,
                    }),
                |id| spawn_caches.template_store.get(id).is_some(),
                |id| gameobject_template_store.contains(id),
                |id| map_store.get(id).is_some(),
            ),
        );
        let conv_db2 =
            wow_data::load_conversation_lines_db2_like_cpp(data_dir, locale).unwrap_or_default();
        let (conv_lines, conv_actors, conv_tpls) =
            wow_database::world::load_conversation_data_rows_like_cpp(world_db)
                .await
                .unwrap_or_default();
        let conversation_store = {
            let meta = spawn_metadata.lock().ok();
            Arc::new(
                wow_data::ConversationDataStoreLikeCpp::from_sources_like_cpp(
                    conv_db2,
                    conv_lines
                        .into_iter()
                        .map(|r| wow_data::ConversationLineTemplateLikeCpp {
                            id: r.id,
                            ui_camera_id: r.ui_camera_id,
                            actor_idx: r.actor_idx,
                            flags: r.flags,
                            chat_type: r.chat_type,
                        }),
                    conv_actors
                        .into_iter()
                        .map(|r| wow_data::ConversationActorRowLikeCpp {
                            conversation_id: r.conversation_id,
                            conversation_actor_id: r.conversation_actor_id,
                            conversation_actor_guid: r.conversation_actor_guid,
                            idx: r.idx,
                            creature_id: r.creature_id,
                            creature_display_info_id: r.creature_display_info_id,
                            no_actor_object: r.no_actor_object,
                            active_player_object: r.active_player_object,
                        }),
                    conv_tpls
                        .into_iter()
                        .map(|r| wow_data::ConversationTemplateRowLikeCpp {
                            id: r.id,
                            first_line_id: r.first_line_id,
                            texture_kit_id: r.texture_kit_id,
                            flags: r.flags,
                            script_name: r.script_name,
                        }),
                    |id| spawn_caches.template_store.get(id).is_some(),
                    |sid| {
                        meta.as_ref().is_some_and(|m| {
                            m.spawn_store()
                                .spawn_data(wow_map::SpawnObjectType::Creature, sid)
                                .is_some()
                        })
                    },
                    |id| spawn_caches.display_store.get(id).is_some(),
                ),
            )
        };
        wow_world_core::session::global_conversation_script_registry_like_cpp()
            .set_conversation_store_like_cpp(Some(Arc::clone(&conversation_store)));
        let (ev_steps, ev_names) = wow_database::world::load_event_script_rows_like_cpp(world_db)
            .await
            .unwrap_or_default();
        let event_scripts = Arc::new(wow_data::EventScriptStoreLikeCpp::from_rows_like_cpp(
            ev_steps.into_iter().filter_map(|r| {
                Some(wow_data::EventScriptStepLikeCpp {
                    event_id: r.id,
                    delay_secs: r.delay,
                    command: wow_data::ScriptCommandLikeCpp::from_u32(r.command)?,
                    datalong: r.datalong,
                    datalong2: r.datalong2,
                    dataint: r.dataint,
                    x: r.x,
                    y: r.y,
                    z: r.z,
                    o: r.o,
                })
            }),
            ev_names.into_iter().map(|r| (r.id, r.script_name)),
        ));
        let spell_scripts = Arc::new(wow_data::SpellScriptStoreLikeCpp::from_rows_like_cpp(
            wow_database::world::load_spell_script_rows_like_cpp(world_db)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter_map(|r| {
                    Some((
                        r.eff_index,
                        wow_data::EventScriptStepLikeCpp {
                            event_id: r.id,
                            delay_secs: r.delay,
                            command: wow_data::ScriptCommandLikeCpp::from_u32(r.command)?,
                            datalong: r.datalong,
                            datalong2: r.datalong2,
                            dataint: r.dataint,
                            x: r.x,
                            y: r.y,
                            z: r.z,
                            o: r.o,
                        },
                    ))
                }),
        ));
        Arc::new(wow_world::session::CreatureTextCatalogsLikeCpp::from_loaded_parts_like_cpp(texts, Arc::new(wow_data::SmartTalkCatalogLikeCpp::default()), bct, say, yell, emote, realm_id).with_smart_scripts_like_cpp(smart_store).with_spell_store_like_cpp(spell_store).with_equipment_store_like_cpp(equipment_store).with_criteria_tree_catalog_like_cpp(criteria_tree_catalog).with_phase_stores_like_cpp(phase_store, phase_group_store).with_waypoint_paths_like_cpp(waypoint_paths).with_summon_template_catalogs_like_cpp(Arc::clone(&spawn_caches.template_store), Arc::clone(&spawn_caches.difficulty_store), Arc::clone(&spawn_caches.base_stats_store), spawn_caches.health_rates, Arc::clone(&spawn_caches.model_info_store)).with_summon_extras_like_cpp(Arc::clone(&spawn_caches.creature_equipment_store), Arc::clone(&spawn_caches.creature_addon_store), Arc::clone(&spawn_caches.chr_classes_store), Arc::clone(&spawn_caches.power_type_store)).with_summon_groups_like_cpp(summon_group_store).with_scene_stores_like_cpp(scene_template_store, scene_script_package_store).with_conversations_like_cpp(conversation_store).with_condition_store_like_cpp(condition_store).with_conversation_condition_catalogs_like_cpp(player_condition_store, faction_store, Some(battle_pet_registry), server_expansion).with_area_table_store_like_cpp(area_table_store).with_quest_store_like_cpp(quest_store).with_item_stores_like_cpp(item_store, item_stats_store).with_taxi_network_catalog_like_cpp(taxi_network_catalog).with_spell_visual_stores_like_cpp(spell_x_spell_visual_store, difficulty_store).with_spell_duration_store_like_cpp(spell_duration_store).with_map_store_like_cpp(map_store).with_event_scripts_like_cpp(event_scripts).with_spell_scripts_like_cpp(spell_scripts).with_event_trigger_hook_like_cpp(Arc::new(|script_name, event_id, target_guid, source_guid, map_id, instance_id| wow_script::event::on_event_trigger_like_cpp(wow_script::event::EventTriggerContextLikeCpp { script_name, event_id, target_guid, source_guid, map_id, instance_id }))).with_broadcast_text_locales_like_cpp(bct_locales).with_spawn_group_hook_like_cpp({ let sg_caches = spawn_caches.clone(); let sg_meta = Arc::clone(&spawn_metadata); Arc::new(move |map, group_id, spawn, flags| { let Ok(meta) = sg_meta.lock() else { return false; }; let group = wow_map::SpawnStore::spawn_group_template_for_map(meta.spawn_group_templates(), group_id, map.map_id()); if spawn { let out = map.spawn_group_spawn_loaded_grid_records_like_cpp(group, (flags & 0x01) != 0, (flags & 0x02) != 0, meta.spawn_store(), |m, obj_type, spawn_id, _force| match obj_type { wow_map::SpawnObjectType::Creature => crate::runtime::map::build_loaded_grid_creature_spawn_group_spawn_record_like_cpp(m, obj_type, spawn_id, &meta, &sg_caches), wow_map::SpawnObjectType::GameObject => crate::runtime::map::build_loaded_grid_gameobject_respawn_record_like_cpp(m, obj_type, spawn_id, &meta, &sg_caches), wow_map::SpawnObjectType::AreaTrigger => None }); out.executed_loaded_grid_spawns > 0 || out.applied_active_change.is_some() } else { let out = map.spawn_group_despawn_like_cpp(group, (flags & 0x04) != 0, meta.spawn_store()); out.objects_removed > 0 || out.applied_inactive_change.is_some() } }) }).with_compat_go_pool_update_hook_like_cpp({ let go_caches = spawn_caches.clone(); let go_meta = Arc::clone(&spawn_metadata); Arc::new(move |map, go_guid, is_delete| { let Ok(meta) = go_meta.lock() else { return false; }; if is_delete { map.gameobject_delete_with_pool_update_loaded_grid_records_like_cpp(go_guid, meta.spawn_store(), meta.pool_mgr_like_cpp(), wow_map::pool_explicit_roll_like_cpp, wow_map::pool_choose_equal_indices_like_cpp, |m, obj_type, spawn_id| crate::runtime::map::build_loaded_grid_gameobject_respawn_record_like_cpp(m, obj_type, spawn_id, &meta, &go_caches)).is_some_and(|out| out.pool_update_represented) } else { let spawn_id = map.get_typed_game_object(go_guid).map_or(0, |go| go.spawn_id()); let pool_id = meta.spawn_store().spawn_data(wow_map::SpawnObjectType::GameObject, spawn_id).map_or(0, |s| s.pool_id); if pool_id == 0 { return false; } map.update_pool_loaded_grid_records_like_cpp(pool_id, wow_map::SpawnObjectType::GameObject, spawn_id, meta.spawn_store(), meta.pool_mgr_like_cpp(), wow_map::pool_explicit_roll_like_cpp, wow_map::pool_choose_equal_indices_like_cpp, |m, obj_type, sid| crate::runtime::map::build_loaded_grid_gameobject_respawn_record_like_cpp(m, obj_type, sid, &meta, &go_caches)).is_ok() } }) }).with_game_event_control_hook_like_cpp(Arc::new(move |start, event_id| { let Ok(mut meta) = spawn_metadata.lock() else { return false; }; let now = crate::runtime::current_unix_time_secs_like_cpp(); let active = meta.game_event_active_set_like_cpp().is_active_event_like_cpp(event_id); if start { if active { return false; } let met = meta.are_world_event_conditions_met_like_cpp(event_id); let out = meta.start_game_event_like_cpp(event_id, true, now, met); if matches!(out, spawn_store_loader::GameEventStartOutcomeLikeCpp::Started(_)) { crate::runtime::enqueue_manual_game_event_outcome_like_cpp(spawn_store_loader::GameEventUpdateOutcomeLikeCpp { current_time_secs: now, start_outcomes: vec![out], ..Default::default() }); true } else { false } } else { if !active { return false; } let out = meta.stop_game_event_like_cpp(event_id, true, now); if matches!(out, spawn_store_loader::GameEventStopOutcomeLikeCpp::Stopped(_)) { crate::runtime::enqueue_manual_game_event_outcome_like_cpp(spawn_store_loader::GameEventUpdateOutcomeLikeCpp { current_time_secs: now, stop_outcomes: vec![out], ..Default::default() }); true } else { false } } })).with_post_lifecycle_hook_like_cpp(wow_world::session::boss_encounter_post_lifecycle_hook_like_cpp(boss_hook_config)))
    }

    /// Read the registry snapshots before any guard.
    pub(crate) fn collect_inputs_like_cpp(
        &self,
        canonical_map_manager: &SharedCanonicalMapManager,
        registry: &PlayerRegistry,
    ) -> CanonicalCreatureTickInputsLikeCpp {
        let tap_index = build_tap_group_index_like_cpp(self.group_registry.as_ref());
        CanonicalCreatureTickInputsLikeCpp {
            attackers: collect_player_melee_attackers_like_cpp(registry, &tap_index),
            aggro_candidates: collect_creature_aggro_candidates_with_canonical_like_cpp(
                registry,
                Some(canonical_map_manager),
            ),
            chase_targets: collect_chase_target_snapshots_like_cpp(registry),
            terrain: self.terrain.clone(),
        }
    }
}

/// What the deferred delivery of one executor tick reached.
#[derive(Debug, Default)]
pub(crate) struct CanonicalCreatureDeliverySummaryLikeCpp {
    pub(crate) player_melee: RuntimePlayerMeleeDeliverySummaryLikeCpp,
    pub(crate) lifecycle: RuntimeVisibilityRefreshDeliverySummaryLikeCpp,
    pub(crate) movement: RuntimeDeliverySummaryLikeCpp,
    pub(crate) aggro: RuntimeCreatureAttackStartDeliverySummaryLikeCpp,
    pub(crate) aggro_plan: RuntimeDeliverySummaryLikeCpp,
    pub(crate) spell_plan: RuntimeDeliverySummaryLikeCpp,
    pub(crate) melee: RuntimeCreatureMeleeDeliverySummaryLikeCpp,
    pub(crate) melee_plan: RuntimeDeliverySummaryLikeCpp,
}

/// Deliver one executor tick's deferred output, after every guard is released,
/// in phase order: player melee results, the lifecycle visibility refresh, the
/// movement plan, the committed attack starts and stops, the aggro plan, the
/// spell plan, the creature melee results and the melee plan. The respawn statements are not here: the loop submits them under
/// the mutation-order gate before releasing it.
pub(crate) fn deliver_canonical_creature_phases_like_cpp(
    outcome: &wow_world::session::AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    registry: &PlayerRegistry,
) -> CanonicalCreatureDeliverySummaryLikeCpp {
    CanonicalCreatureDeliverySummaryLikeCpp {
        player_melee: deliver_player_melee_results_like_cpp(
            &outcome.player_melee.commands,
            registry,
        ),
        lifecycle: deliver_creature_lifecycle_refreshes_like_cpp(
            &outcome.lifecycle.refresh_map_keys,
            registry,
        ),
        movement: deliver_runtime_plan_like_cpp(&outcome.movement.plan, registry),
        aggro: deliver_committed_creature_combat_commands_like_cpp(
            &outcome.aggro_committed_starts,
            &outcome.aggro_committed_stops,
            registry,
        ),
        aggro_plan: deliver_runtime_plan_like_cpp(&outcome.aggro.plan, registry),
        spell_plan: deliver_runtime_plan_like_cpp(&outcome.spell.plan, registry),
        melee: deliver_creature_melee_damage_commands_like_cpp(&outcome.melee.commands, registry),
        melee_plan: deliver_runtime_plan_like_cpp(&outcome.melee.plan, registry),
    }
}
