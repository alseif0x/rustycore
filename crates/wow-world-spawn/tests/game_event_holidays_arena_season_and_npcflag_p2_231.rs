// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.231 spawn-loader integration tests (isolated process for global stores):
//! 1. `Holidays.db2` global store resolution during `load_canonical_spawn_store_like_cpp`
//!    applying C++ `GameEventMgr::SetHolidayEventTime` (recomputing `start`, `length`,
//!    `occurence` without deferring validation) and sanitizing missing holiday IDs /
//!    out-of-range `holidayStage`.
//! 2. `game_event_arena_seasons` loading + `start_system_and_arena_season_like_cpp`
//!    (`GameEventMgr::StartArenaSeason`, `GameEventMgr.cpp:969-992`) activating the
//!    configured arena season event without duplicating an already-active event.
//! 3. Spawn-time `GameEventMgr::GetNPCFlag` (`creature_loaded_grid` +
//!    `install_global_game_event_npc_flag_hook_like_cpp`) ORing active `game_event_npcflag`
//!    bits onto newly spawned creature `npc_flags`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use wow_constants::NPCFlags1;
use wow_data::{
    AreaTriggerTemplateStore, CreatureAddonStoreLikeCpp, CreatureBaseStatsRecordLikeCpp,
    CreatureBaseStatsStoreLikeCpp, CreatureClassificationHealthRatesLikeCpp,
    CreatureDifficultyRecordLikeCpp, CreatureDifficultyStoreLikeCpp, CreatureDisplayInfoStore,
    CreatureEquipmentStoreLikeCpp, CreatureModelDataStore, CreatureModelInfoLikeCpp,
    CreatureModelInfoStoreLikeCpp, CreatureModelSelectionRandomLikeCpp,
    CreatureTemplateLifecycleModelLikeCpp, CreatureTemplateLifecycleRecordLikeCpp,
    CreatureTemplateLifecycleStoreLikeCpp, HolidaysEntry, HolidaysStore, MapDifficultyStore,
    MapEntry, MapStore, SpawnGroupTemplateStore,
};
use wow_game_events::{
    GAME_EVENT_YEAR_MINUTES_LIKE_CPP, GameEventNpcFlagRecordLikeCpp, GameEventNpcFlagsLikeCpp,
    GameEventSizingLikeCpp, GameEventStartOutcomeLikeCpp, GameEventStateLikeCpp,
};
use wow_map::{
    SpawnData, SpawnGroupFlags, SpawnGroupTemplateData, SpawnObjectType, SpawnPosition, SpawnStore,
};
use wow_persistence::{
    CanonicalSpawnCatalogLoadOutcomeLikeCpp, CanonicalSpawnCatalogPersistencePortLikeCpp,
    GameEventArenaSeasonPersistenceRowLikeCpp, GameEventConditionSaveLoadOutcomeLikeCpp,
    GameEventDataPersistenceRowLikeCpp, GameEventPersistenceMutationLikeCpp,
    GameEventPersistenceMutationOutcomeLikeCpp, GameEventPersistencePortLikeCpp,
    GameEventWorldCatalogLoadOutcomeLikeCpp, GameEventWorldCatalogPersistencePortLikeCpp,
    GameEventWorldCatalogPrefixLikeCpp, GameEventWorldCatalogSuffixLikeCpp,
    PersistenceFutureLikeCpp, PoolAutospawnCandidatePersistenceRowLikeCpp,
    PoolMemberKindPersistenceLikeCpp, PoolMemberPersistenceRowLikeCpp, WaypointPathCatalogLikeCpp,
};
use wow_world_spawn::creature_loaded_grid::{
    LoadedGridCreatureRandomSourceLikeCpp, build_loaded_grid_creature_inputs_from_db_like_cpp,
};
use wow_world_spawn::spawn_store_loader::{
    CanonicalSpawnMetadataLikeCpp, CreatureSpawnRuntimeRowLikeCpp,
    install_global_game_event_npc_flag_hook_like_cpp, load_canonical_spawn_store_like_cpp,
};

struct EmptySpawnCatalog;

impl CanonicalSpawnCatalogPersistencePortLikeCpp for EmptySpawnCatalog {
    fn load_creature_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::CreatureSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_waypoint_paths_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<WaypointPathCatalogLikeCpp>,
    > {
        Box::pin(async {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(WaypointPathCatalogLikeCpp {
                paths: Vec::new(),
                nodes: Vec::new(),
            })
        })
    }

    fn load_creature_formations_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::CreatureFormationPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_gameobject_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::GameObjectSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_area_trigger_spawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::AreaTriggerSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_linked_respawns_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::LinkedRespawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_pool_templates_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::PoolTemplatePersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_pool_members_like_cpp(
        &self,
        _kind: PoolMemberKindPersistenceLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolMemberPersistenceRowLikeCpp>>,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_pool_autospawn_candidates_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolAutospawnCandidatePersistenceRowLikeCpp>>,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_spawn_group_members_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::SpawnGroupMemberPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async { CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
}

struct EmptyCharEvents;

impl GameEventPersistencePortLikeCpp for EmptyCharEvents {
    fn load_condition_saves_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, GameEventConditionSaveLoadOutcomeLikeCpp> {
        Box::pin(async { GameEventConditionSaveLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn execute_mutation_like_cpp<'a>(
        &'a self,
        _mutation: GameEventPersistenceMutationLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GameEventPersistenceMutationOutcomeLikeCpp> {
        Box::pin(async { GameEventPersistenceMutationOutcomeLikeCpp::Applied })
    }
}

struct TestGameEventWorldCatalog {
    prefix: GameEventWorldCatalogPrefixLikeCpp,
    suffix: GameEventWorldCatalogSuffixLikeCpp,
}

impl GameEventWorldCatalogPersistencePortLikeCpp for TestGameEventWorldCatalog {
    fn load_prefix_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GameEventWorldCatalogLoadOutcomeLikeCpp<GameEventWorldCatalogPrefixLikeCpp>,
    > {
        let prefix = self.prefix.clone();
        Box::pin(async move { GameEventWorldCatalogLoadOutcomeLikeCpp::Loaded(prefix) })
    }

    fn load_suffix_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GameEventWorldCatalogLoadOutcomeLikeCpp<GameEventWorldCatalogSuffixLikeCpp>,
    > {
        let suffix = self.suffix.clone();
        Box::pin(async move { GameEventWorldCatalogLoadOutcomeLikeCpp::Loaded(suffix) })
    }
}

struct ZeroRandom;

impl CreatureModelSelectionRandomLikeCpp for ZeroRandom {
    fn weighted_model_roll_like_cpp(&mut self, _total_weight: f32) -> f32 {
        0.0
    }

    fn other_gender_roll_zero_like_cpp(&mut self) -> bool {
        false
    }
}

impl LoadedGridCreatureRandomSourceLikeCpp for ZeroRandom {
    fn select_creature_level_like_cpp(&mut self, min_level: u8, _max_level: u8) -> u8 {
        min_level
    }
}

fn pack_wow_date(
    year_offset_or_31: u32,
    month_1_based: u32,
    day_1_based: u32,
    hour: u32,
    min: u32,
) -> u32 {
    ((year_offset_or_31 & 0x1F) << 24)
        | (((month_1_based - 1) & 0x0F) << 20)
        | (((day_1_based - 1) & 0x3F) << 14)
        | ((hour & 0x1F) << 6)
        | (min & 0x3F)
}

#[tokio::test]
async fn holiday_db2_timing_arena_season_startup_and_spawn_npc_flags_p2_231() {
    let mut duration = [0_u16; 10];
    duration[0] = 24; // 1 day
    duration[1] = 48; // 2 days (stage 2)
    let mut date = [0_u32; 16];
    date[0] = pack_wow_date(31, 6, 21, 10, 0); // Fixed yearly June 21 10:00 UTC

    let holidays = HolidaysStore::from_entries([HolidaysEntry {
        id: 341,
        region: 0,
        looping: 0,
        holiday_name_id: 0,
        holiday_description_id: 0,
        priority: 0,
        calendar_filter_type: -1,
        flags: 0,
        world_state_expression_id: 0,
        duration,
        date,
        calendar_flags: [0; 10],
        texture_file_data_id: [0; 3],
    }]);
    HolidaysStore::install_global_live_store_like_cpp(Arc::new(holidays));

    let world_catalog = TestGameEventWorldCatalog {
        prefix: GameEventWorldCatalogPrefixLikeCpp {
            max_event_entry: Some(60),
            events: vec![
                // Event 1: valid holiday 341, stage 2 -> SetHolidayEventTime must rewrite length/occurence/start.
                GameEventDataPersistenceRowLikeCpp {
                    event_id: 1,
                    start: 100,
                    end: 4_000_000_000,
                    occurence: 99,
                    length: 10,
                    holiday_id: 341,
                    holiday_stage: 2,
                    description: "Midsummer Stage 2".into(),
                    state_raw: GameEventStateLikeCpp::Normal as u8,
                    announce: 0,
                },
                // Event 2: unknown holiday 9999 -> must reset holiday_id to 0.
                GameEventDataPersistenceRowLikeCpp {
                    event_id: 2,
                    start: 100,
                    end: 4_000_000_000,
                    occurence: 1440,
                    length: 60,
                    holiday_id: 9999,
                    holiday_stage: 1,
                    description: "Unknown Holiday".into(),
                    state_raw: GameEventStateLikeCpp::Normal as u8,
                    announce: 0,
                },
                // Event 3: out-of-range holidayStage 15 -> must reset holiday_stage to 0.
                GameEventDataPersistenceRowLikeCpp {
                    event_id: 3,
                    start: 100,
                    end: 4_000_000_000,
                    occurence: 1440,
                    length: 60,
                    holiday_id: 341,
                    holiday_stage: 15,
                    description: "Bad Holiday Stage".into(),
                    state_raw: GameEventStateLikeCpp::Normal as u8,
                    announce: 0,
                },
                // Event 55: Arena Season 32 event (inactive by schedule until StartArenaSeason).
                GameEventDataPersistenceRowLikeCpp {
                    event_id: 55,
                    start: 3_900_000_000,
                    end: 4_000_000_000,
                    occurence: 518_400,
                    length: 518_400,
                    holiday_id: 0,
                    holiday_stage: 0,
                    description: "Arena Season 32".into(),
                    state_raw: GameEventStateLikeCpp::Internal as u8,
                    announce: 0,
                },
            ],
            prerequisites: Vec::new(),
            conditions: Vec::new(),
        },
        suffix: GameEventWorldCatalogSuffixLikeCpp {
            quest_conditions: Vec::new(),
            pools: Vec::new(),
            creature_guids: Vec::new(),
            gameobject_guids: Vec::new(),
            equipment_ids: Vec::new(),
            model_equips: Vec::new(),
            creature_quest_relations: Vec::new(),
            gameobject_quest_relations: Vec::new(),
            npc_flags: Vec::new(),
            npc_vendors: Vec::new(),
            arena_seasons: vec![GameEventArenaSeasonPersistenceRowLikeCpp {
                season: 32,
                event_id: 55,
            }],
        },
    };

    let maps = MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]);
    let transport_maps = std::collections::HashSet::new();
    let (mut metadata, report) = load_canonical_spawn_store_like_cpp(
        &EmptySpawnCatalog,
        &EmptyCharEvents,
        &world_catalog,
        &maps,
        &MapDifficultyStore::from_entries([]),
        &transport_maps,
        &SpawnGroupTemplateStore::default(),
        &CreatureEquipmentStoreLikeCpp::default(),
        &AreaTriggerTemplateStore::default(),
        |_| false,
        |_| wow_data::ScriptIdLikeCpp(0),
    )
    .await
    .expect("load_canonical_spawn_store_like_cpp must succeed");

    HolidaysStore::clear_global_live_store_like_cpp();

    // 1. Holidays.db2 timing & sanitization checks.
    assert_eq!(
        report.game_events.holiday_validation_deferred, 0,
        "installed HolidaysStore must resolve holiday timing without deferring"
    );
    let ev1 = metadata.game_event_like_cpp(1).unwrap();
    assert_eq!(ev1.length, 48 * 60);
    assert_eq!(ev1.occurence, GAME_EVENT_YEAR_MINUTES_LIKE_CPP);
    assert!(
        ev1.start > 1_000_000_000,
        "start time must be rewritten from Holidays.db2"
    );

    let ev2 = metadata.game_event_like_cpp(2).unwrap();
    assert_eq!(ev2.holiday_id, 0, "unknown holiday_id must be reset to 0");

    let ev3 = metadata.game_event_like_cpp(3).unwrap();
    assert_eq!(
        ev3.holiday_stage, 0,
        "out-of-range holidayStage must be reset to 0"
    );

    // 2. StartSystem + StartArenaSeason parity.
    let boot_now = 1_750_000_000_u64;
    let boot_outcome = metadata.start_system_and_arena_season_like_cpp(boot_now, 32);
    assert!(
        metadata
            .game_event_active_set_like_cpp()
            .is_active_event_like_cpp(55),
        "StartArenaSeason(32) must activate mapped event 55"
    );
    assert!(
        boot_outcome.start_outcomes.iter().any(|o| matches!(
            o,
            GameEventStartOutcomeLikeCpp::Started(s) if s.event_id == 55 && s.active_added
        )),
        "StartArenaSeason must merge newly started event 55 into start_outcomes"
    );
    assert!(
        metadata
            .start_arena_season_like_cpp(32, boot_now + 10)
            .is_none(),
        "already-active arena season event must not emit duplicate side-effect outcome"
    );

    // 3. Spawn-time GameEventMgr::GetNPCFlag parity in creature_loaded_grid.
    let spawn_id = 77_001_u64;
    let entry = 50_001_u32;
    let mut npc_flags_store = GameEventNpcFlagsLikeCpp::from_game_event_sizing_like_cpp(
        GameEventSizingLikeCpp::from_max_event_entry_like_cpp(Some(60)),
    );
    assert!(npc_flags_store.push_record_like_cpp(
        55,
        GameEventNpcFlagRecordLikeCpp {
            spawn_id,
            npcflag: u64::from(NPCFlags1::VENDOR.bits()),
        },
    ));
    let mut meta_for_npc = CanonicalSpawnMetadataLikeCpp::new(SpawnStore::new(), BTreeMap::new())
        .with_game_event_npc_flags_like_cpp(npc_flags_store);
    meta_for_npc
        .game_event_active_set_mut_like_cpp()
        .add_active_event_like_cpp(55);
    let shared_meta = Arc::new(Mutex::new(meta_for_npc));
    install_global_game_event_npc_flag_hook_like_cpp(&shared_meta);

    let spawn = SpawnData {
        object_type: SpawnObjectType::Creature,
        spawn_id,
        map_id: 0,
        db_data: true,
        spawn_group: SpawnGroupTemplateData {
            group_id: 0,
            name: String::new(),
            map_id: 0,
            flags: SpawnGroupFlags::SYSTEM,
        },
        id: entry,
        spawn_point: SpawnPosition {
            x: 10.0,
            y: 20.0,
            z: 0.0,
            orientation: 0.0,
        },
        phase_use_flags: 0,
        phase_id: 0,
        phase_group: 0,
        terrain_swap_map: -1,
        spawn_difficulties: vec![0],
        pool_id: 0,
        spawn_time_secs: 60,
        script_id: 0,
        string_id: String::new(),
    };
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id,
        model_id: 100,
        equipment_id: 0,
        wander_distance: 0.0,
        curhealth: 100,
        curmana: 0,
        movement_type: 0,
        npc_flags: Some(u64::from(NPCFlags1::GOSSIP.bits())),
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: 0,
        swim_allowed: false,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: 0,
        random_movement_type: 0,
        interaction_pause_timer_ms: 0,
        string_id: String::new(),
        spawn_time_secs: 60,
    };
    let template_store = CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        CreatureTemplateLifecycleRecordLikeCpp {
            entry,
            name: "Event Vendor NPC".into(),
            ai_name: String::new(),
            script_name: String::new(),
            required_expansion: 0,
            unit_class: 1,
            trainer_class: 0,
            faction: 35,
            npc_flags: u64::from(NPCFlags1::GOSSIP.bits()),
            scale: 1.0,
            speed_walk: 2.5,
            speed_run: 7.0,
            spells: [0; 8],
            classification: 0,
            damage_school: 0,
            base_variance: 1.0,
            regen_health: true,
            unit_flags: 0,
            unit_flags2: 0,
            unit_flags3: 0,
            flags_extra: 0,
            creature_type: 7,
            family: 0,
            movement_type: 0,
            ground_movement_type: 0,
            swim_allowed: false,
            flight_movement_type: 0,
            rooted: false,
            chase_movement_type: 0,
            random_movement_type: 0,
            interaction_pause_timer_ms: 0,
            vehicle_id: 0,
            string_id: String::new(),
            models: vec![CreatureTemplateLifecycleModelLikeCpp {
                creature_display_id: 100,
                display_scale: 1.0,
                probability: 1.0,
            }],
        },
    ]);
    let difficulty_store = CreatureDifficultyStoreLikeCpp::from_records(
        [CreatureDifficultyRecordLikeCpp {
            entry,
            difficulty_id: 0,
            min_level: 80,
            max_level: 80,
            health_scaling_expansion: 0,
            health_modifier: 1.0,
            mana_modifier: 1.0,
            armor_modifier: 1.0,
            damage_modifier: 1.0,
            creature_difficulty_id: 0,
            type_flags: 0,
            type_flags2: 0,
            loot_id: 0,
            pickpocket_loot_id: 0,
            skin_loot_id: 0,
            gold_min: 0,
            gold_max: 0,
            static_flags: [0; 8],
        }],
        |_| 1.0,
    );
    let base_stats_store = CreatureBaseStatsStoreLikeCpp::from_records([(
        80,
        1,
        CreatureBaseStatsRecordLikeCpp {
            base_health: [100; 3],
            base_mana: 0,
            base_armor: 0,
            attack_power: 0,
            ranged_attack_power: 0,
            base_damage: [1.0; 3],
        },
    )]);
    let model_info_store =
        CreatureModelInfoStoreLikeCpp::from_entries([CreatureModelInfoLikeCpp {
            display_id: 100,
            bounding_radius: 0.5,
            combat_reach: 1.5,
            display_id_other_gender: 0,
            is_trigger: false,
        }]);
    let display_store = CreatureDisplayInfoStore::from_entries([]);
    let model_store = CreatureModelDataStore::from_entries([]);
    let mut rng = ZeroRandom;

    let (resolved_active, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &template_store,
        &difficulty_store,
        &base_stats_store,
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        0,
        0,
        0,
        true,
        None,
        &mut rng,
    )
    .expect("resolve creature while event active");
    assert_eq!(
        resolved_active.npc_flags,
        u64::from(NPCFlags1::GOSSIP.bits() | NPCFlags1::VENDOR.bits()),
        "spawn-time creature resolution must OR active game_event_npcflag mask"
    );

    // Regression: grid loading invokes the global npcflag hook while already
    // holding the shared `CanonicalSpawnMetadataLikeCpp` mutex; must not deadlock.
    {
        let _held_guard = shared_meta.lock().unwrap();
        assert_eq!(
            wow_game_events::global_game_event_active_npc_flags_like_cpp(spawn_id),
            u64::from(NPCFlags1::VENDOR.bits()),
            "re-entrant npcflag read while CanonicalSpawnMetadata mutex is held must use snapshot without deadlocking"
        );
    }

    shared_meta
        .lock()
        .unwrap()
        .game_event_active_set_mut_like_cpp()
        .remove_active_event_like_cpp(55);
    let (resolved_inactive, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &template_store,
        &difficulty_store,
        &base_stats_store,
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        0,
        0,
        0,
        true,
        None,
        &mut rng,
    )
    .expect("resolve creature after event stops");
    assert_eq!(
        resolved_inactive.npc_flags,
        u64::from(NPCFlags1::GOSSIP.bits())
    );
    wow_game_events::install_global_game_event_npc_flag_hook_like_cpp(None);
}
