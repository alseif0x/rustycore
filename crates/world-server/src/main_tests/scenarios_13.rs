//! Server scenarios (13) for [`super`] (split from main_tests.rs under #628).

use super::*;

#[test]
fn creature_melee_damage_delivery_filters_registry_state_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 9001, 90_057);
    let wrong_map = ObjectGuid::create_player(1, 58);
    let wrong_instance = ObjectGuid::create_player(1, 59);
    let not_in_world = ObjectGuid::create_player(1, 60);
    let missing = ObjectGuid::create_player(1, 61);
    let (wrong_map_info, wrong_map_rx) =
        make_registry_player_like_cpp(530, 0, Position::ZERO, true);
    let (wrong_instance_info, wrong_instance_rx) =
        make_registry_player_like_cpp(571, 9, Position::ZERO, true);
    let (not_in_world_info, not_in_world_rx) =
        make_registry_player_like_cpp(571, 0, Position::ZERO, false);
    registry.register_or_replace(wrong_map, wrong_map_info, Default::default());
    registry.register_or_replace(wrong_instance, wrong_instance_info, Default::default());
    registry.register_or_replace(not_in_world, not_in_world_info, Default::default());

    let make_command =
        |victim_guid| wow_world::session::mailbox::ApplyCreatureMeleeDamageLikeCppCommand {
            attacker_guid: attacker,
            victim_guid,
            map_id: 571,
            instance_id: 0,
            damage: 5,
            over_damage: -1,
            target_level: 80,
            victim_health_after: 95,
            victim_health_state_revision_after: 1,
            hit_info: wow_packet::packets::combat::HIT_INFO_AFFECTS_VICTIM,
            victim_state: wow_packet::packets::combat::VICTIM_STATE_HIT,
            original_damage: 5,
            absorbed: 0,
            mana_spent: 0,
            absorb_consumptions: Vec::new(),
            split_combat_log_packets: Vec::new(),
            self_share_health_updates: Vec::new(),
        };
    let commands = vec![
        make_command(wrong_map),
        make_command(wrong_instance),
        make_command(not_in_world),
        make_command(missing),
    ];
    let summary = deliver_creature_melee_damage_commands_like_cpp(&commands, &registry);

    assert_eq!(summary.commands_seen, 4);
    assert_eq!(summary.candidates_seen, 3);
    assert_eq!(summary.candidates_queued, 0);
    assert_eq!(summary.candidates_skipped_wrong_map, 1);
    assert_eq!(summary.candidates_skipped_wrong_instance, 1);
    assert_eq!(summary.candidates_skipped_not_in_world, 1);
    assert_eq!(summary.candidates_skipped_missing_victim, 1);
    assert!(wrong_map_rx.try_recv().is_err());
    assert!(wrong_instance_rx.try_recv().is_err());
    assert!(not_in_world_rx.try_recv().is_err());
}
#[test]
fn creature_melee_damage_delivery_poisoned_durable_rail_counts_send_failed_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let victim = ObjectGuid::create_player(1, 62);
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 9001, 90_058);
    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(1);
    let (command_tx, _command_rx) = flume::bounded::<SessionCommand>(1);
    let mut info = player_registration_fixture_like_cpp(send_tx, command_tx, "MeleeFull");
    info.placement.map_id = 571;
    info.placement.instance_id = 0;
    info.placement.is_in_world = true;
    let durable = Arc::clone(&info.durable_creature_runtime_commands_like_cpp);
    let _ = std::thread::spawn(move || {
        let _guard = durable.lock().unwrap();
        panic!("poison durable rail for delivery failure coverage");
    })
    .join();
    registry.register_or_replace(victim, info, Default::default());

    let commands = vec![
        wow_world::session::mailbox::ApplyCreatureMeleeDamageLikeCppCommand {
            attacker_guid: attacker,
            victim_guid: victim,
            map_id: 571,
            instance_id: 0,
            damage: 5,
            over_damage: -1,
            target_level: 80,
            victim_health_after: 95,
            victim_health_state_revision_after: 1,
            hit_info: wow_packet::packets::combat::HIT_INFO_AFFECTS_VICTIM,
            victim_state: wow_packet::packets::combat::VICTIM_STATE_HIT,
            original_damage: 5,
            absorbed: 0,
            mana_spent: 0,
            absorb_consumptions: Vec::new(),
            split_combat_log_packets: Vec::new(),
            self_share_health_updates: Vec::new(),
        },
    ];
    let summary = deliver_creature_melee_damage_commands_like_cpp(&commands, &registry);

    assert_eq!(summary.commands_seen, 1);
    assert_eq!(summary.candidates_seen, 1);
    assert_eq!(summary.candidates_queued, 0);
    assert_eq!(summary.send_failed, 1);
}
#[test]
fn creature_melee_damage_delivery_preserves_every_swing_when_general_queue_is_full_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let victim = ObjectGuid::create_player(1, 64);
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 9001, 90_063);
    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(1);
    let (command_tx, command_rx) = flume::bounded::<SessionCommand>(1);
    let mut info = player_registration_fixture_like_cpp(send_tx, command_tx.clone(), "MeleeRetry");
    info.placement.map_id = 571;
    info.placement.instance_id = 0;
    info.placement.is_in_world = true;
    registry.register_or_replace(victim, info, Default::default());
    let command = wow_world::session::mailbox::ApplyCreatureMeleeDamageLikeCppCommand {
        attacker_guid: attacker,
        victim_guid: victim,
        map_id: 571,
        instance_id: 0,
        damage: 5,
        over_damage: -1,
        target_level: 80,
        victim_health_after: 95,
        victim_health_state_revision_after: 7,
        hit_info: wow_packet::packets::combat::HIT_INFO_AFFECTS_VICTIM,
        victim_state: wow_packet::packets::combat::VICTIM_STATE_HIT,
        original_damage: 5,
        absorbed: 0,
        mana_spent: 0,
        absorb_consumptions: Vec::new(),
        split_combat_log_packets: Vec::new(),
        self_share_health_updates: Vec::new(),
    };
    command_tx
        .send(SessionCommand::ApplyCreatureMeleeDamageLikeCpp(
            command.clone(),
        ))
        .unwrap();

    let mut latest = command.clone();
    latest.victim_health_after = 90;
    latest.victim_health_state_revision_after = 8;
    let summary = deliver_creature_melee_damage_commands_like_cpp(&[command, latest], &registry);
    assert_eq!(summary.candidates_queued, 2);
    assert_eq!(summary.send_failed, 0);
    assert_eq!(command_rx.len(), 1, "bounded general queue remains full");
    let commands = drain_durable_creature_runtime_commands_like_cpp(&registry, victim);
    assert_eq!(
        commands.len(),
        2,
        "every committed swing remains observable"
    );
    let SessionCommand::ApplyCreatureMeleeDamageLikeCpp(first) = &commands[0] else {
        panic!("expected first durable melee command");
    };
    let SessionCommand::ApplyCreatureMeleeDamageLikeCpp(second) = &commands[1] else {
        panic!("expected second durable melee command");
    };
    assert_eq!(first.victim_health_after, 95);
    assert_eq!(first.victim_health_state_revision_after, 7);
    assert_eq!(second.victim_health_after, 90);
    assert_eq!(second.victim_health_state_revision_after, 8);
}

pub(super) fn empty_game_event_update_outcome_for_db_bridge_like_cpp()
-> spawn_store_loader::GameEventUpdateOutcomeLikeCpp {
    spawn_store_loader::GameEventUpdateOutcomeLikeCpp {
        current_time_secs: 650,
        scanned_event_ids: vec![],
        check_outcomes: vec![],
        next_check_outcomes: vec![],
        queued_activation_event_ids: vec![],
        queued_deactivation_event_ids: vec![],
        start_outcomes: vec![],
        stop_outcomes: vec![],
        negative_spawn_event_ids: vec![],
        world_nextphase_finished: vec![],
        world_conditions_save_requested: vec![],
        invalid_check_outcomes: vec![],
        invalid_next_check_outcomes: vec![],
        next_event_delay_secs_before_padding: 0,
        next_update_delay_millis: 1_000,
    }
}

pub(super) fn assert_game_event_save_operation_like_cpp(
    operation: &GameEventWorldEventStateDbOperationLikeCpp,
    event_id: u8,
    state: u8,
    next_start: i64,
) {
    assert_eq!(operation.event_id, event_id);
    assert_eq!(
        operation.kind,
        GameEventWorldEventStateDbOperationKindLikeCpp::Save
    );
    assert_eq!(
        operation.mutation,
        wow_persistence::GameEventPersistenceMutationLikeCpp::SaveWorldEventState {
            event_id,
            state,
            next_start,
        }
    );
}

pub(super) fn game_event_live_update_npc_vendor_record_like_cpp(
    spawn_id: wow_map::SpawnId,
    entry: u32,
    item: u32,
    vendor_type: u8,
) -> spawn_store_loader::GameEventNpcVendorRecordLikeCpp {
    spawn_store_loader::GameEventNpcVendorRecordLikeCpp {
        spawn_id,
        guid: spawn_id,
        entry,
        item,
        maxcount: 0,
        incrtime: 0,
        extended_cost: 0,
        vendor_type,
        item_type: vendor_type,
        bonus_list_ids: Vec::new(),
        player_condition_id: 0,
        ignore_filtering: false,
        event_npc_flag_low32: 0,
    }
}

pub(super) fn game_event_live_update_npc_vendor_metadata_like_cpp(
    max_event_entry: u32,
    records: &[(u16, wow_map::SpawnId, u32, u32, u8)],
) -> spawn_store_loader::CanonicalSpawnMetadataLikeCpp {
    let mut vendors =
        spawn_store_loader::GameEventNpcVendorsLikeCpp::from_game_event_max_entry_like_cpp(Some(
            max_event_entry,
        ));
    for (event_id, spawn_id, entry, item, vendor_type) in records {
        assert!(vendors.push_record_like_cpp(
            *event_id,
            game_event_live_update_npc_vendor_record_like_cpp(
                *spawn_id,
                *entry,
                *item,
                *vendor_type,
            ),
        ));
    }
    spawn_store_loader::CanonicalSpawnMetadataLikeCpp::new(SpawnStore::new(), BTreeMap::new())
        .with_game_event_npc_vendors_like_cpp(vendors)
}

pub(super) fn live_npc_flags_like_cpp(
    manager: &wow_map::MapManager,
    map_id: u32,
    spawn_id: wow_map::SpawnId,
) -> u32 {
    manager
        .find_map(map_id, 0)
        .expect("test map")
        .map()
        .get_creature_by_spawn_id_like_cpp(spawn_id)
        .expect("test live creature")
        .ai_ownership()
        .npc_flags
}

pub(super) fn live_npc_flags2_like_cpp(
    manager: &wow_map::MapManager,
    map_id: u32,
    spawn_id: wow_map::SpawnId,
) -> u32 {
    manager
        .find_map(map_id, 0)
        .expect("test map")
        .map()
        .get_creature_by_spawn_id_like_cpp(spawn_id)
        .expect("test live creature")
        .ai_ownership()
        .npc_flags2
}

pub(super) fn respawn_db_save_mutation_fixture_like_cpp(
    spawn_id: u64,
    respawn_time: i64,
) -> RespawnPersistenceMutationLikeCpp {
    let RespawnDbSaveQueueOutcomeLikeCpp::Queued(save) = queue_respawn_db_save_like_cpp(
        wow_map::ManagedMapKind::World,
        false,
        571,
        0,
        RespawnInfoLikeCpp {
            object_type: SpawnObjectType::Creature,
            spawn_id,
            entry: 42,
            respawn_time,
            grid_id: 7,
        },
    ) else {
        panic!("world-map fixture must queue REP_RESPAWN");
    };
    save.mutation
}

pub(super) fn respawn_db_delete_mutation_fixture_like_cpp(
    spawn_id: u64,
) -> RespawnPersistenceMutationLikeCpp {
    let RespawnDbDeleteQueueOutcomeLikeCpp::Queued(delete) = queue_respawn_db_delete_like_cpp(
        wow_map::ManagedMapKind::World,
        false,
        571,
        0,
        SpawnObjectType::Creature,
        spawn_id,
    ) else {
        panic!("world-map fixture must queue DEL_RESPAWN");
    };
    delete.mutation
}

pub(super) fn variable_loaded_grid_creature_respawn_caches_like_cpp(
    entry: u32,
) -> LoadedGridCreatureRespawnCachesLikeCpp {
    variable_loaded_grid_creature_respawn_caches_with_vehicle_id_like_cpp(entry, 0)
}

pub(super) fn variable_loaded_grid_creature_respawn_caches_with_vehicle_id_like_cpp(
    entry: u32,
    vehicle_id: u32,
) -> LoadedGridCreatureRespawnCachesLikeCpp {
    variable_loaded_grid_creature_respawn_caches_with_vehicle_id_and_difficulty_like_cpp(
        entry, vehicle_id, 2,
    )
}

pub(super) fn variable_loaded_grid_creature_respawn_caches_with_vehicle_id_and_difficulty_like_cpp(
    entry: u32,
    vehicle_id: u32,
    difficulty_id: u8,
) -> LoadedGridCreatureRespawnCachesLikeCpp {
    LoadedGridCreatureRespawnCachesLikeCpp {
        realm_id: 1,
        phase_stores: Default::default(),
        template_store: Arc::new(
            wow_data::CreatureTemplateLifecycleStoreLikeCpp::from_templates([
                wow_data::CreatureTemplateLifecycleRecordLikeCpp {
                    entry,
                    name: "Variable Level Live Creature".to_string(),
                    ai_name: String::new(),
                    script_name: String::new(),
                    required_expansion: 2,
                    faction: 35,
                    npc_flags: 0,
                    speed_walk: 1.0,
                    speed_run: 1.14286,
                    scale: 1.0,
                    classification: 0,
                    damage_school: wow_constants::spell::SpellSchools::Normal as u8,
                    unit_flags: 0,
                    unit_flags2: 0,
                    unit_flags3: 0,
                    creature_type: 0,
                    family: 0,
                    trainer_class: 0,
                    unit_class: 1,
                    vehicle_id,
                    movement_type: 1,
                    ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
                    swim_allowed: true,
                    flight_movement_type: 0,
                    rooted: false,
                    chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
                    random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
                    interaction_pause_timer_ms:
                        wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
                    flags_extra: 0,
                    string_id: String::new(),
                    regen_health: true,
                    base_variance: 0.0,
                    spells: [0; 8],
                    models: vec![wow_data::CreatureTemplateLifecycleModelLikeCpp {
                        creature_display_id: 111,
                        display_scale: 1.0,
                        probability: 100.0,
                    }],
                },
            ]),
        ),
        sparring_store: Arc::new(wow_data::CreatureTemplateSparringStoreLikeCpp::default()),
        difficulty_store: Arc::new(wow_data::CreatureDifficultyStoreLikeCpp::from_records(
            [wow_data::CreatureDifficultyRecordLikeCpp {
                entry,
                difficulty_id,
                min_level: 18,
                max_level: 20,
                health_scaling_expansion: -1,
                health_modifier: 2.0,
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
        )),
        base_stats_store: Arc::new(wow_data::CreatureBaseStatsStoreLikeCpp::from_records([
            (18, 1, creature_base_stats_record_like_cpp(180)),
            (19, 1, creature_base_stats_record_like_cpp(190)),
            (20, 1, creature_base_stats_record_like_cpp(200)),
        ])),
        chr_classes_store: Arc::new(
            wow_data::character_progression::ChrClassesStore::from_entries([]),
        ),
        power_type_store: Arc::new(
            wow_data::character_progression::PowerTypeStore::from_entries([]),
        ),
        health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp::default(),
        display_store: Arc::new(wow_data::CreatureDisplayInfoStore::from_entries([])),
        model_store: Arc::new(wow_data::CreatureModelDataStore::from_entries([])),
        model_info_store: Arc::new(wow_data::CreatureModelInfoStoreLikeCpp::from_entries([
            wow_data::CreatureModelInfoLikeCpp {
                display_id: 111,
                bounding_radius: 0.0,
                combat_reach: 1.5,
                display_id_other_gender: 0,
                is_trigger: false,
            },
            wow_data::CreatureModelInfoLikeCpp {
                display_id: 999,
                bounding_radius: 0.0,
                combat_reach: 1.5,
                display_id_other_gender: 0,
                is_trigger: false,
            },
        ])),
        creature_equipment_store: Arc::new(wow_data::CreatureEquipmentStoreLikeCpp::default()),
        creature_addon_store: Arc::new(wow_data::CreatureAddonStoreLikeCpp::default()),
        spell_x_spell_visual_store: Arc::new(wow_data::SpellXSpellVisualStore::from_entries([])),
        vehicle_store: Arc::new(vehicle_store_for_loaded_grid_test(vehicle_id)),
        vehicle_seat_store: Arc::new(vehicle_seat_store_for_loaded_grid_test()),
        vehicle_accessory_store: Arc::new(wow_data::VehicleAccessoryStoreLikeCpp::from_parts(
            [],
            [],
        )),
        gameobject_template_store: Arc::new(
            wow_data::GameObjectTemplateLifecycleStoreLikeCpp::default(),
        ),
        gameobject_override_store: Arc::new(
            wow_data::GameObjectOverrideLifecycleStoreLikeCpp::default(),
        ),
    }
}
pub(super) fn vehicle_store_for_loaded_grid_test(vehicle_id: u32) -> wow_data::VehicleStore {
    if vehicle_id == 0 {
        return wow_data::VehicleStore::from_entries([]);
    }
    let mut seat_ids = [0u16; 8];
    seat_ids[0] = 700;
    seat_ids[2] = 701;
    wow_data::VehicleStore::from_entries([wow_data::VehicleEntry {
        id: vehicle_id,
        flags: 0,
        flags_b: 0,
        seat_ids,
    }])
}

pub(super) fn vehicle_seat_store_for_loaded_grid_test() -> wow_data::VehicleSeatStore {
    wow_data::VehicleSeatStore::from_entries([
        wow_data::VehicleSeatEntry {
            id: 700,
            attachment_offset_x: 0.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 0.0,
            flags: wow_data::VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
            flags_b: 0,
            flags_c: 0,
        },
        wow_data::VehicleSeatEntry {
            id: 701,
            attachment_offset_x: 0.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 0.0,
            flags: 0,
            flags_b: 0,
            flags_c: 0,
        },
    ])
}

pub(super) fn creature_base_stats_record_like_cpp(
    base_health: u32,
) -> wow_data::CreatureBaseStatsRecordLikeCpp {
    wow_data::CreatureBaseStatsRecordLikeCpp {
        base_health: [base_health / 4, base_health / 2, base_health],
        base_mana: 50,
        base_armor: 0,
        attack_power: 0,
        ranged_attack_power: 0,
        base_damage: [1.0, 2.0, 3.0],
    }
}

pub(super) fn test_spawn_metadata<const N: usize>(
    groups: [(u32, u32); N],
) -> super::spawn_store_loader::CanonicalSpawnMetadataLikeCpp {
    test_spawn_metadata_with_flags(
        groups.map(|(group_id, map_id)| (group_id, map_id, SpawnGroupFlags::NONE)),
    )
}

pub(super) fn test_spawn_metadata_with_flags<const N: usize>(
    groups: [(u32, u32, SpawnGroupFlags); N],
) -> super::spawn_store_loader::CanonicalSpawnMetadataLikeCpp {
    let mut store = SpawnStore::new();
    let mut templates = BTreeMap::new();
    let mut rows = Vec::new();
    for (index, (group_id, map_id, flags)) in groups.into_iter().enumerate() {
        templates.insert(
            group_id,
            SpawnGroupTemplateData {
                group_id,
                name: format!("test group {group_id}"),
                map_id: wow_map::spawn::SPAWNGROUP_MAP_UNSET,
                flags,
            },
        );
        let spawn_id = u64::try_from(index).expect("test index fits") + 1;
        let spawn = test_spawn(spawn_id, map_id);
        store.add_object_spawn(&spawn, |_| false);
        rows.push(SpawnGroupMemberRow {
            group_id,
            spawn_type: SpawnObjectType::Creature as u8,
            spawn_id,
        });
    }
    store.apply_spawn_groups_like_cpp(&mut templates, rows);
    super::spawn_store_loader::CanonicalSpawnMetadataLikeCpp::new(store, templates)
}

pub(super) fn test_spawn_metadata_with_explicit_spawn_ids<const N: usize>(
    groups: [(u32, u32, SpawnGroupFlags, u64); N],
) -> super::spawn_store_loader::CanonicalSpawnMetadataLikeCpp {
    let mut store = SpawnStore::new();
    let mut templates = BTreeMap::new();
    let mut rows = Vec::new();
    for (group_id, map_id, flags, spawn_id) in groups {
        templates.insert(
            group_id,
            SpawnGroupTemplateData {
                group_id,
                name: format!("test group {group_id}"),
                map_id: wow_map::spawn::SPAWNGROUP_MAP_UNSET,
                flags,
            },
        );
        let spawn = test_spawn(spawn_id, map_id);
        store.add_object_spawn(&spawn, |_| false);
        rows.push(SpawnGroupMemberRow {
            group_id,
            spawn_type: SpawnObjectType::Creature as u8,
            spawn_id,
        });
    }
    store.apply_spawn_groups_like_cpp(&mut templates, rows);
    super::spawn_store_loader::CanonicalSpawnMetadataLikeCpp::new(store, templates)
}

pub(super) fn test_spawn(spawn_id: u64, map_id: u32) -> SpawnData {
    SpawnData {
        object_type: SpawnObjectType::Creature,
        spawn_id,
        map_id,
        db_data: true,
        spawn_group: SpawnGroupTemplateData::default_group(),
        id: 42,
        spawn_point: SpawnPosition::new(0.0, 0.0, 0.0, 0.0),
        phase_use_flags: 0,
        phase_id: 0,
        phase_group: 0,
        terrain_swap_map: -1,
        pool_id: 0,
        spawn_time_secs: 120,
        spawn_difficulties: vec![0],
        script_id: 0,
        string_id: String::new(),
    }
}

pub(super) fn mapid_condition(spawn_group_id: u32, expected_map_id: u32) -> Condition {
    Condition {
        source_type: ConditionSourceType::SpawnGroup,
        source_group: 0,
        source_entry: spawn_group_id as i32,
        source_id: 0,
        condition_type: ConditionType::MapId,
        condition_value1: expected_map_id,
        ..Condition::default()
    }
}

pub(super) fn unique_temp_dir(name: &str) -> PathBuf {
    let mut path = env::temp_dir();
    path.push(format!(
        "rustycore_world_server_{name}_{}",
        std::process::id()
    ));

    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("temp dir failed");
    path
}

// ── Slice 4A.1b: routing tests ───────────────────────────────────────────
// C++ anchors:
//   Object.cpp : WorldObject::SendMessageToSet (~1746-1764)
//   GridNotifiersImpl.h : MessageDistDeliverer::Visit(PlayerMapType&) (~43-46)
//   GridNotifiers.h : MessageDistDeliverer::SendPacket

pub(super) fn make_source_guid() -> ObjectGuid {
    ObjectGuid::create_world_object(wow_core::guid::HighGuid::Creature, 0, 1, 571, 0, 1, 1)
}

pub(super) fn make_nearby_visible_event_like_cpp(
    map_id: u16,
    instance_id: u32,
    source_position: Position,
    range: f32,
    required_3d: bool,
) -> wow_world::runtime_plan::RuntimeEvent {
    wow_world::runtime_plan::RuntimeEvent {
        source_guid: make_source_guid(),
        recipients: wow_world::runtime_plan::RecipientRule::NearbyVisible {
            source_guid: make_source_guid(),
            map_id,
            instance_id,
            source_position,
            range,
            required_3d,
        },
        packet_bytes: vec![0xAA, 0xBB],
    }
}

pub(super) fn make_creature_spell_runtime_plan_like_cpp(
    target_guid: ObjectGuid,
) -> (
    wow_world::runtime_plan::RuntimePlan,
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
) {
    use wow_packet::packets::spell::{
        SpellCastLogData, SpellCastVisual, SpellGoPkt, SpellLogPowerData, SpellStartPkt,
        SpellTargetData,
    };

    let caster_guid = make_source_guid();
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 3, 1, 571, 0, 12_345, 77);
    let visual = SpellCastVisual {
        spell_visual_id: 987,
        script_visual_id: 0,
    };
    let target = SpellTargetData {
        flags: 0x2,
        unit: target_guid,
        item: ObjectGuid::EMPTY,
        ..Default::default()
    };
    let start_bytes = SpellStartPkt {
        cast_data: Default::default(),
        caster: caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: 12_345,
        visual: visual.clone(),
        cast_flags: 0x0000_0002,
        cast_flags_ex: 0,
        cast_time_ms: 0,
        target: target.clone(),
    }
    .to_bytes();
    let go = SpellGoPkt {
        cast_data: Default::default(),
        caster: caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: 12_345,
        visual,
        cast_flags: 0x0004_0100,
        cast_flags_ex: 0,
        cast_time_ms: 123,
        target,
        hit_targets: vec![target_guid],
        miss_targets: Vec::new(),
    };
    let basic_go_bytes = go.to_bytes();
    let full_go_bytes = go.to_full_log_bytes_like_cpp(&SpellCastLogData {
        health: 321,
        attack_power: 45,
        spell_power: 0,
        armor: 67,
        power_data: vec![SpellLogPowerData {
            power_type: 0,
            amount: 89,
            cost: 0,
        }],
    });
    let plan = wow_world::runtime_plan::RuntimePlan {
        events: vec![wow_world::runtime_plan::RuntimeEvent {
            source_guid: caster_guid,
            recipients: wow_world::runtime_plan::RecipientRule::NearbyVisibleDurableSpellCast {
                source_guid: caster_guid,
                map_id: 571,
                instance_id: 0,
                source_position: Position::ZERO,
                range: 100.0,
                required_3d: false,
                basic_go_packet_bytes: basic_go_bytes.clone(),
                full_go_packet_bytes: full_go_bytes.clone(),
            },
            packet_bytes: start_bytes.clone(),
        }],
    };
    (plan, start_bytes, basic_go_bytes, full_go_bytes)
}

pub(super) fn make_registry_player_like_cpp(
    map_id: u16,
    instance_id: u32,
    position: Position,
    is_in_world: bool,
) -> (
    PlayerSessionRegistrationLikeCpp,
    flume::Receiver<SessionCommand>,
) {
    let (send_tx, _send_rx) = flume::bounded(4);
    let (command_tx, command_rx) = flume::bounded(4);
    let mut info = player_registration_fixture_like_cpp(send_tx, command_tx, "Tester");
    info.placement.map_id = map_id;
    info.placement.instance_id = instance_id;
    info.placement.position = position;
    info.placement.is_in_world = is_in_world;
    (info, command_rx)
}

pub(super) fn add_canonical_test_player_on_map_like_cpp(
    canonical: &wow_world::SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    map_id: u32,
    instance_id: u32,
    health: u64,
) {
    let mut player = Player::new(Some(1), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_name("RuntimeVictim");
    player
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    player.unit_mut().world_mut().relocate(position);
    player.unit_mut().world_mut().object_mut().add_to_world();
    player.unit_mut().set_level(80);
    player.unit_mut().set_faction(1);
    player.unit_mut().set_max_health(health);
    player.unit_mut().set_health(health);

    canonical
        .lock()
        .unwrap()
        .create_world_map(map_id, instance_id)
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
        .unwrap();
}

pub(super) fn add_canonical_test_creature_on_map_like_cpp(
    canonical: &wow_world::SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    map_id: u32,
    instance_id: u32,
    health: u64,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature.unit_mut().world_mut().object_mut().set_entry(9002);
    creature
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    creature.unit_mut().world_mut().relocate(position);
    creature.unit_mut().world_mut().set_combat_reach(1.0);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(health);
    creature.unit_mut().set_health(health);

    canonical
        .lock()
        .unwrap()
        .create_world_map(map_id, instance_id)
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}
