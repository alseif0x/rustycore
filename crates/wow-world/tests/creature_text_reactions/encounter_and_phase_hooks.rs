// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Encounter, timed-criteria, and SmartAI phase-shift integration tests,
//! split from `creature_text_reactions.rs` (`L15` / `L18` / `#48`).

use super::*;

#[test]
fn timed_criteria_hook_delivers_start_update_and_expired_deleted_packets() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptTriggeredGameEventLikeCpp;
    use wow_world_instances::{
        CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP, instance_script_clear_like_cpp,
    };

    let (map_id, instance_id) = (533_u16, 44_444_u32);
    instance_script_clear_like_cpp(map_id, instance_id);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 301),
        "Runner",
        "enUS",
        1,
        map_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_101,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1_118,
        start_event: CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        start_asset: 30_001,
        start_timer_secs: 5,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: true,
    });
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp();
    let snapshot = || registry.creature_text_recipients(|_| None);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 30_001,
            source_guid: Some(p1.guid),
            target_guid: None,
        });
    let mut dirty = Vec::new();
    let start_deliv = hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&start_deliv, &registry), 1);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CriteriaUpdate as u16);

    let exp_deliv = hook(&catalogs, &manager, &snapshot, None, 5_000, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&exp_deliv, &registry), 1);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CriteriaDeleted as u16);
    assert_eq!(pkts[0].1, 9_101_u32.to_le_bytes());

    instance_script_clear_like_cpp(map_id, instance_id);
}

#[test]
fn smart_phase_id_and_group_deliver_phase_shift_change_only_to_mutated_player() {
    use wow_ai::{
        SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
        SmartTargetType,
    };
    use wow_data::phase::PHASE_ENTRY_FLAG_PERSONAL;
    use wow_data::{PhaseEntry, PhaseGroupStore, PhaseStore, PhaseXPhaseGroupEntry};
    use wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand;
    use wow_world_creature::{
        AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
        CreatureExecutionOwnerLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
    };

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager, &registry, ObjectGuid::create_player(1, 8901), "Phased", "enUS", 1, 0,
        Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let p2 = register_player(
        &manager, &registry, ObjectGuid::create_player(1, 8902), "Bystander", "enUS", 1, 0,
        Position::new(2.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let c1_guid = ObjectGuid::create_creature_like_cpp(0, 0, 98_901, 98_901);
    let c2_guid = ObjectGuid::create_creature_like_cpp(0, 0, 98_902, 98_902);
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        for (guid, entry, spawn_id) in [(c1_guid, 98_901, 98_901), (c2_guid, 98_902, 98_902)] {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().object_mut().set_entry(entry);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut().world_mut().relocate(Position::new(1.0, 0.0, 0.0, 0.0));
            c.set_spawn_id(spawn_id);
            map.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap()).unwrap();
        }
    }
    let row = |entry: i64, id: u32, act: SmartActionType, p0: u32, tgt: SmartTargetType| SmartScriptHolder {
        entry_or_guid: entry, source_type: SmartScriptType::Creature, event_id: id, link: 0,
        difficulties: Vec::new(), event_type: SmartEventType::Aggro as u8, event_phase_mask: 0,
        event_chance: 100, event_flags: 0, event_params: [0; 5], event_param_string: String::new(),
        action_type: act as u8, action_params: [p0, 1, 0, 0, 0, 0, 0],
        target_type: tgt as u8, target_params: [0; 4],
        target_x: 0.0, target_y: 0.0, target_z: 0.0, target_o: 0.0,
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        row(98_901, 1, SmartActionType::SetIngamePhaseId, 180, SmartTargetType::ActionInvoker),
        row(98_901, 2, SmartActionType::SetIngamePhaseId, 180, SmartTargetType::ActionInvoker),
        row(98_901, 3, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::Self_),
        row(98_902, 1, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::ActionInvoker),
        row(98_902, 2, SmartActionType::SetIngamePhaseGroup, 55, SmartTargetType::ActionInvoker),
    ]));
    let phase_store = Arc::new(PhaseStore::from_entries([
        PhaseEntry { id: 180, flags: PHASE_ENTRY_FLAG_PERSONAL },
        PhaseEntry { id: 181, flags: 0 },
    ]));
    let group_store = Arc::new(PhaseGroupStore::from_entries(
        &phase_store,
        [PhaseXPhaseGroupEntry { id: 1, phase_id: 181, phase_group_id: 55 }],
    ));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_phase_stores_like_cpp(phase_store, group_store);
    let aggro = |caster: ObjectGuid, victim: ObjectGuid| {
        let out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
            admission: CreatureExecutionAdmissionLikeCpp::Admitted,
            owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
            clock_advanced_ms: 0,
            admitted_diff_ms: 0,
            admitted_creatures: vec![(0, 0, caster)],
            player_melee: Default::default(),
            lifecycle: Default::default(),
            movement: Default::default(),
            aggro: Default::default(),
            aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
                attacker_guid: caster, victim_guid: victim, previous_victim_guid: None,
                map_id: 0, instance_id: 0, packet_already_broadcast: false,
            }],
            aggro_committed_stops: Vec::new(),
            spell_phase_executed: false,
            spell: Default::default(),
            melee: Default::default(),
        };
        run_admitted_creature_smart_scripts_like_cpp(&out, &catalogs, &manager, &registry, |_| None, None)
    };

    // c1: SetIngamePhaseId(180) + duplicate + creature-targeted SetIngamePhaseGroup(55) -> 1 pkt to p1, 0 to p2.
    aggro(c1_guid, p1.guid);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::PhaseShiftChange as u16);
    assert!(drain_packets(&p2.send_rx).is_empty());

    // c2: SetIngamePhaseGroup(55) + duplicate -> 1 pkt to p1, 0 to p2.
    aggro(c2_guid, p1.guid);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::PhaseShiftChange as u16);
    assert!(drain_packets(&p2.send_rx).is_empty());
}

#[test]
fn defeat_dungeon_encounter_awards_criteria_and_achievement_packets() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
        CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptInstanceDataEventLikeCpp;
    use wow_world_instances::{
        InstanceScriptStateLikeCpp, drain_pending_completed_dungeon_encounters_like_cpp,
        instance_script_clear_like_cpp, instance_script_get_guid_data_like_cpp,
        instance_script_register_like_cpp, push_pending_completed_dungeon_encounter_like_cpp,
    };

    let (map_id, inst_a, inst_b) = (533_u16, 55_555_u32, 55_556_u32);
    instance_script_clear_like_cpp(map_id, inst_a);
    let _ = drain_pending_completed_dungeon_encounters_like_cpp();
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player_in_instance(
        &manager, &registry, ObjectGuid::create_player(1, 9001), "Raider", "enUS", 1,
        map_id, inst_a, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let p_other = register_player_in_instance(
        &manager, &registry, ObjectGuid::create_player(1, 9002), "OtherInst", "enUS", 1,
        map_id, inst_b, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0, false,
    );
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_a, [b'N', b'X'], 1);
    script.bosses[0].dungeon_encounter_id = Some(1_118);
    instance_script_register_like_cpp(script);

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (id, asset) in [(9_201, 1_118), (9_202, 1_119)] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id, criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter, asset,
            start_event: 0, start_asset: 0, start_timer_secs: 0,
            fail_event: 0, fail_asset: 0, reset_on_start: false,
        });
    }
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_203, criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent, asset: 40_001,
        start_event: 0, start_asset: 0, start_timer_secs: 0,
        fail_event: 0, fail_asset: 0, reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_204, criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent, asset: 0,
        start_event: 0, start_asset: 0, start_timer_secs: 0,
        fail_event: 0, fail_asset: 0, reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 9_301, parent_id: 0, criteria_id: Some(9_201),
        operator: CriteriaTreeOperatorLikeCpp::Complete, amount: 1, flags: 0,
        achievement_id: Some(578),
    });
    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    catalogs.virtual_realm = 42;
    let hook = boss_encounter_post_lifecycle_hook_like_cpp();
    let snapshot = || registry.creature_text_recipients(|_| None);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.instance_data_events.push(SmartScriptInstanceDataEventLikeCpp {
        map_id, instance_id: inst_a, field: 0, data: 3, is_boss_state: true, guid: None,
    });
    smart.instance_data_events.push(SmartScriptInstanceDataEventLikeCpp {
        map_id, instance_id: inst_a, field: 9, data: 0, is_boss_state: false, guid: Some(p1.guid),
    });
    let mut dirty = Vec::new();
    let deliv = hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv, &registry), 3);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::AchievementEarned as u16,
            ServerOpcodes::BossKill as u16,
        ]
    );
    assert_eq!(pkts[2].1, 1_118_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());
    assert_eq!(instance_script_get_guid_data_like_cpp(map_id, inst_a, 9), Some(p1.guid));

    // Duplicate Done produces no additional packets.
    assert!(hook(&catalogs, &manager, &snapshot, None, 0, Some(&smart), &mut dirty).is_empty());

    // Pending completed encounter queue drains and awards criteria 9_202 + BossKill to inst_a only.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_119);
    let deliv2 = hook(&catalogs, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv2, &registry), 2);
    let pkts2 = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::CriteriaUpdate as u16, ServerOpcodes::BossKill as u16]
    );
    assert_eq!(pkts2[1].1, 1_119_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());

    // BossKill still fires when criteria_tree_catalog is None.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_120);
    let no_cat = CreatureTextCatalogsLikeCpp::default();
    let deliv3 = hook(&no_cat, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv3, &registry), 1);
    let pkts3 = drain_packets(&p1.send_rx);
    assert_eq!(pkts3[0], (ServerOpcodes::BossKill as u16, 1_120_u32.to_le_bytes().to_vec()));

    // PlayerTriggerGameEvent (73) matches exact non-zero event_id (not wildcard 9_204).
    let mut ev_smart = SmartScriptTickSummaryLikeCpp::default();
    ev_smart.triggered_game_events.push(wow_world_creature::SmartScriptTriggeredGameEventLikeCpp {
        map_id, instance_id: inst_a, event_id: 40_001, source_guid: Some(p1.guid), target_guid: None,
    });
    let deliv4 = hook(&catalogs, &manager, &snapshot, None, 0, Some(&ev_smart), &mut dirty);
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv4, &registry), 1);
    let pkts4 = drain_packets(&p1.send_rx);
    assert_eq!(pkts4[0].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(&pkts4[0].1[..4], &9_203_u32.to_le_bytes());

    // Boss summon marks (map_id, inst_a) dirty for coalesced visibility refresh.
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 16_028, 9300);
    {
        let mut g = manager.lock().unwrap();
        let mut b = Creature::new(false);
        b.unit_mut().world_mut().object_mut().create(boss_guid);
        b.unit_mut().world_mut().set_map(u32::from(map_id), inst_a).unwrap();
        b.unit_mut().set_max_health(100);
        b.unit_mut().set_health(100);
        g.find_map_mut(u32::from(map_id), inst_a).unwrap().map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(b).unwrap()).unwrap();
    }
    wow_world_instances::push_pending_boss_encounter_actions_like_cpp(
        map_id, inst_a, boss_guid,
        vec![wow_world_instances::BossEncounterActionLikeCpp::SummonCreature { entry: 93_999, count: 1 }],
    );
    let _ = hook(&catalogs, &manager, &snapshot, None, 0, None, &mut dirty);
    assert_eq!(dirty, vec![(map_id, inst_a)]);

    instance_script_clear_like_cpp(map_id, inst_a);
}
