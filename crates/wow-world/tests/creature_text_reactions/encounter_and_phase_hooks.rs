// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Encounter, timed-criteria, and SmartAI phase-shift integration tests,
//! split from `creature_text_reactions.rs` (`L15` / `L18` / `#48`).

use super::*;

pub(super) static PENDING_ENCOUNTER_QUEUE_TEST_LOCK: std::sync::Mutex<()> =
    std::sync::Mutex::new(());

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

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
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
    let start_deliv = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    assert_eq!(
        deliver_creature_text_packets_like_cpp(&start_deliv, &registry),
        1
    );
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CriteriaUpdate as u16);

    let exp_deliv = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        5_000,
        None,
        &mut dirty,
    );
    assert_eq!(
        deliver_creature_text_packets_like_cpp(&exp_deliv, &registry),
        1
    );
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
        &manager,
        &registry,
        ObjectGuid::create_player(1, 8901),
        "Phased",
        "enUS",
        1,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let p2 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 8902),
        "Bystander",
        "enUS",
        1,
        0,
        Position::new(2.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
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
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(1.0, 0.0, 0.0, 0.0));
            c.set_spawn_id(spawn_id);
            map.map_mut()
                .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
                .unwrap();
        }
    }
    let row = |entry: i64, id: u32, act: SmartActionType, p0: u32, tgt: SmartTargetType| {
        SmartScriptHolder {
            entry_or_guid: entry,
            source_type: SmartScriptType::Creature,
            event_id: id,
            link: 0,
            difficulties: Vec::new(),
            event_type: SmartEventType::Aggro as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 0,
            event_params: [0; 5],
            event_param_string: String::new(),
            action_type: act as u8,
            action_params: [p0, 1, 0, 0, 0, 0, 0],
            target_type: tgt as u8,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        }
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        row(
            98_901,
            1,
            SmartActionType::SetIngamePhaseId,
            180,
            SmartTargetType::ActionInvoker,
        ),
        row(
            98_901,
            2,
            SmartActionType::SetIngamePhaseId,
            180,
            SmartTargetType::ActionInvoker,
        ),
        row(
            98_901,
            3,
            SmartActionType::SetIngamePhaseGroup,
            55,
            SmartTargetType::Self_,
        ),
        row(
            98_902,
            1,
            SmartActionType::SetIngamePhaseGroup,
            55,
            SmartTargetType::ActionInvoker,
        ),
        row(
            98_902,
            2,
            SmartActionType::SetIngamePhaseGroup,
            55,
            SmartTargetType::ActionInvoker,
        ),
    ]));
    let phase_store = Arc::new(PhaseStore::from_entries([
        PhaseEntry {
            id: 180,
            flags: PHASE_ENTRY_FLAG_PERSONAL,
        },
        PhaseEntry { id: 181, flags: 0 },
    ]));
    let group_store = Arc::new(PhaseGroupStore::from_entries(
        &phase_store,
        [PhaseXPhaseGroupEntry {
            id: 1,
            phase_id: 181,
            phase_group_id: 55,
        }],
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
                attacker_guid: caster,
                victim_guid: victim,
                previous_victim_guid: None,
                map_id: 0,
                instance_id: 0,
                packet_already_broadcast: false,
            }],
            aggro_committed_stops: Vec::new(),
            spell_phase_executed: false,
            spell: Default::default(),
            melee: Default::default(),
        };
        run_admitted_creature_smart_scripts_like_cpp(
            &out,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        )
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
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9001),
        "Raider",
        "enUS",
        1,
        map_id,
        inst_a,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let p_other = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9002),
        "OtherInst",
        "enUS",
        1,
        map_id,
        inst_b,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_a, [b'N', b'X'], 1);
    script.bosses[0].dungeon_encounter_id = Some(1_118);
    instance_script_register_like_cpp(script);

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (id, asset) in [(9_201, 1_118), (9_202, 1_119)] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
    }
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_203,
        criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
        asset: 40_001,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 9_204,
        criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 9_301,
        parent_id: 0,
        criteria_id: Some(9_201),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(578),
    });
    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    catalogs.virtual_realm = 42;
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let snapshot = || registry.creature_text_recipients(|_| None);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_a,
            field: 0,
            data: 3,
            is_boss_state: true,
            guid: None,
        });
    smart
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_a,
            field: 9,
            data: 0,
            is_boss_state: false,
            guid: Some(p1.guid),
        });
    let mut dirty = Vec::new();
    let deliv = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv, &registry), 5);
    let realm_pkts = drain_packets(&p1.realm_send_rx);
    assert_eq!(realm_pkts.len(), 1);
    assert_eq!(realm_pkts[0].0, ServerOpcodes::Chat as u16);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::InstanceEncounterEnd as u16,
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::AchievementEarned as u16,
            ServerOpcodes::BossKill as u16,
        ]
    );
    assert!(pkts[0].1.is_empty());
    assert_eq!(pkts[3].1, 1_118_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());
    assert_eq!(
        instance_script_get_guid_data_like_cpp(map_id, inst_a, 9),
        Some(p1.guid)
    );

    // Duplicate Done produces no additional packets.
    assert!(
        hook(
            &catalogs,
            &manager,
            &snapshot,
            &|_| None,
            None,
            0,
            Some(&smart),
            &mut dirty
        )
        .is_empty()
    );

    // Pending completed encounter queue drains and awards criteria 9_202 + BossKill to inst_a only.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_119);
    let deliv2 = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        None,
        &mut dirty,
    );
    assert_eq!(
        deliver_creature_text_packets_like_cpp(&deliv2, &registry),
        2
    );
    let pkts2 = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::BossKill as u16
        ]
    );
    assert_eq!(pkts2[1].1, 1_119_u32.to_le_bytes());
    assert!(drain_packets(&p_other.send_rx).is_empty());

    // BossKill still fires when criteria_tree_catalog is None.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_a, 1_120);
    let no_cat = CreatureTextCatalogsLikeCpp::default();
    let deliv3 = hook(
        &no_cat,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        None,
        &mut dirty,
    );
    assert_eq!(
        deliver_creature_text_packets_like_cpp(&deliv3, &registry),
        1
    );
    let pkts3 = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts3[0],
        (
            ServerOpcodes::BossKill as u16,
            1_120_u32.to_le_bytes().to_vec()
        )
    );

    // PlayerTriggerGameEvent (73) matches exact non-zero event_id (not wildcard 9_204).
    let mut ev_smart = SmartScriptTickSummaryLikeCpp::default();
    ev_smart
        .triggered_game_events
        .push(wow_world_creature::SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id: inst_a,
            event_id: 40_001,
            source_guid: Some(p1.guid),
            target_guid: None,
        });
    let deliv4 = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&ev_smart),
        &mut dirty,
    );
    assert_eq!(
        deliver_creature_text_packets_like_cpp(&deliv4, &registry),
        1
    );
    let pkts4 = drain_packets(&p1.send_rx);
    assert_eq!(pkts4[0].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(&pkts4[0].1[..4], &9_203_u32.to_le_bytes());

    // Boss summon marks (map_id, inst_a) dirty for coalesced visibility refresh.
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 16_028, 9300);
    {
        let mut g = manager.lock().unwrap();
        let mut b = Creature::new(false);
        b.unit_mut().world_mut().object_mut().create(boss_guid);
        b.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), inst_a)
            .unwrap();
        b.unit_mut().set_max_health(100);
        b.unit_mut().set_health(100);
        g.find_map_mut(u32::from(map_id), inst_a)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(b).unwrap())
            .unwrap();
    }
    wow_world_instances::push_pending_boss_encounter_actions_like_cpp(
        map_id,
        inst_a,
        boss_guid,
        vec![
            wow_world_instances::BossEncounterActionLikeCpp::SummonCreature {
                entry: 93_999,
                count: 1,
            },
        ],
    );
    let _ = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        None,
        &mut dirty,
    );
    assert_eq!(dirty, vec![(map_id, inst_a)]);

    instance_script_clear_like_cpp(map_id, inst_a);
}

#[test]
fn p2_96_encounter_loot_eligibility_wildcard_rejection_and_lfg_realm_reward() {
    use std::sync::RwLock;
    use wow_data::quest::{
        QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
        QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
        QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
    };
    use wow_data::{
        DifficultyEntry, DifficultyStore, DungeonEncounterEntry, DungeonEncounterStore,
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonRewardLikeCpp,
        LfgDungeonRewardRowLikeCpp, LfgDungeonStoreLikeCpp, LfgDungeonsEntry, LfgDungeonsStore,
        MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
    };
    use wow_instances::{InstanceLockMgr, InstanceLockUpdateEvent, ResetSchedule};
    use wow_social::group::{GROUP_FLAG_LFG_LIKE_CPP, GroupInfo, GroupRegistry};
    use wow_world::session::{
        BossEncounterLfgContextLikeCpp, BossEncounterLockContextLikeCpp,
        BossEncounterPostLifecycleConfigLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::connection_identity::unix_now;
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_instances::lfg_manager::{LfgQueueManagerLikeCpp, LfgStateLikeCpp};
    use wow_world_instances::{
        drain_pending_completed_dungeon_encounters_like_cpp,
        map_db2_entries_downscaled_from_stores_like_cpp,
        push_pending_completed_dungeon_encounter_like_cpp,
    };

    let (map_id, inst_id, enc_id) = (574_u16, 66_601_u32, 2_026_u32);
    let _ = drain_pending_completed_dungeon_encounters_like_cpp();
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p_unlocked = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9601),
        "Eligible",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let p_locked = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9602),
        "Locked",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(1.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let diff = {
        let mut g = manager.lock().unwrap();
        let m = g.find_map_mut(u32::from(map_id), inst_id).unwrap();
        let d = m.difficulty();
        for pg in [p_unlocked.guid, p_locked.guid] {
            if let Some(p) = m.map_mut().get_typed_player_mut(pg) {
                p.unit_mut().set_level(80);
            }
        }
        d
    };
    let diff_u8 = diff;

    // Criteria catalog: exact 97 (crit 96097), exact 165 (crit 96165), plus forbidden wildcard asset 0 for both.
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (id, ctype, asset) in [
        (
            96_097,
            CriteriaTypeLikeCpp::DefeatDungeonEncounterWhileEligibleForLoot,
            enc_id,
        ),
        (
            96_098,
            CriteriaTypeLikeCpp::DefeatDungeonEncounterWhileEligibleForLoot,
            0,
        ),
        (96_165, CriteriaTypeLikeCpp::DefeatDungeonEncounter, enc_id),
        (96_166, CriteriaTypeLikeCpp::DefeatDungeonEncounter, 0),
    ] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id,
            criteria_type: ctype,
            asset,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
    }

    // Lock authority: encounter 2026 at bit 2; lock `p_locked` on bit 2, leave `p_unlocked` free.
    let de_store = Arc::new(DungeonEncounterStore::from_entries([
        DungeonEncounterEntry {
            id: enc_id,
            map_id: map_id as i16,
            difficulty_id: i32::from(diff_u8),
            order_index: 2,
            bit: 2,
            flags: 0,
            faction: -1,
        },
    ]));
    let map_store = Arc::new(MapStore::from_entries([MapEntry {
        id: u32::from(map_id),
        instance_type: 1,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]));
    let map_diff_store = Arc::new(MapDifficultyStore::from_entries([
        MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: u32::from(map_id),
            difficulty_id: diff_u8,
            lock_id: 0,
            reset_interval: 1,
            max_players: 5,
            flags: 0,
        },
        MapDifficultyEntry {
            id: 2,
            message: String::new(),
            map_id: u32::from(map_id),
            difficulty_id: 2,
            lock_id: 0,
            reset_interval: 1,
            max_players: 5,
            flags: 0,
        },
    ]));
    let diff_store = Arc::new(DifficultyStore::from_entries([DifficultyEntry {
        id: u32::from(diff_u8),
        instance_type: 1,
        flags: 0,
        fallback_difficulty_id: 0,
        toggle_difficulty_id: 0,
    }]));
    let now = unix_now().max(1_000) as u64;
    let entries = map_db2_entries_downscaled_from_stores_like_cpp(
        &map_store,
        &map_diff_store,
        &diff_store,
        u32::from(map_id),
        diff,
    )
    .unwrap();
    let mut lock_mgr = InstanceLockMgr::default();
    let lock_ev = InstanceLockUpdateEvent {
        instance_id: inst_id,
        new_data: String::new(),
        instance_completed_encounters_mask: 1u32 << 2,
        completed_encounter_bit: Some(2),
        entrance_world_safe_loc_id: None,
    };
    assert!(
        lock_mgr
            .update_instance_lock_for_player_at(
                p_locked.guid,
                &entries,
                lock_ev.clone(),
                ResetSchedule::default(),
                now,
            )
            .is_some()
    );
    assert!(lock_mgr.update_shared_instance_lock(lock_ev).is_some());

    // LFG authority: `p_locked` in non-LFG group (must be skipped); `p_unlocked` in LFG group (id 901).
    let group_registry = Arc::new(GroupRegistry::new());
    let mut normal_grp = GroupInfo::new(p_locked.guid);
    normal_grp.group_guid = 900;
    normal_grp.group_flags = 0;
    group_registry.register_group_like_cpp(900, normal_grp);
    let mut lfg_grp = GroupInfo::new(p_unlocked.guid);
    lfg_grp.group_guid = 901;
    lfg_grp.group_flags = GROUP_FLAG_LFG_LIKE_CPP;
    group_registry.register_group_like_cpp(901, lfg_grp);

    let q = QuestTemplate {
        id: 24_788,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 80,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 5,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 50_000,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 2,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: "Daily".to_string(),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    };
    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![q]));
    let mk_lfg = |id, type_id, mid, final_encounter_id| LfgDungeonsEntry {
        id,
        name: format!("D{id}"),
        description: String::new(),
        min_level: 80,
        max_level: 80,
        type_id,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: mid,
        difficulty_id: 2,
        min_gear: 0.0,
        group_id: 0,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id,
        count_tank: 1,
        count_healer: 1,
        count_damage: 3,
        min_count_tank: 1,
        min_count_healer: 1,
        min_count_damage: 3,
        bonus_reputation_amount: 0,
        mentor_item_level: 0,
        mentor_char_level: 0,
        flags: [0; 2],
    };
    let lfg_db2 = LfgDungeonsStore::from_entries([
        mk_lfg(
            242,
            LFG_TYPE_HEROIC_LIKE_CPP,
            i16::try_from(map_id).unwrap(),
            enc_id as u16,
        ),
        mk_lfg(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 0),
    ]);
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &lfg_db2,
            &map_diff_store,
            [],
            [LfgDungeonRewardRowLikeCpp {
                dungeon_id: 262,
                reward: LfgDungeonRewardLikeCpp {
                    max_level: 80,
                    first_quest_id: 24_788,
                    other_quest_id: 24_788,
                },
            }],
            &quest_store,
        )
        .store,
    );
    let mut lfg_mgr = LfgQueueManagerLikeCpp::default();
    let _ = lfg_mgr.join_lfg(p_unlocked.guid, None, &[], 0x08, vec![262], now as i64);
    let lfg_gguid = ObjectGuid::create_group(901);
    lfg_mgr.start_dungeon_run_like_cpp(lfg_gguid, 262, 242, vec![(p_unlocked.guid, 1)]);
    let lfg_override = Arc::new(Mutex::new(lfg_mgr));

    let config = BossEncounterPostLifecycleConfigLikeCpp {
        encounter_lock: Some(BossEncounterLockContextLikeCpp {
            instance_lock_mgr: Arc::new(RwLock::new(lock_mgr)),
            dungeon_encounter_store: de_store,
            map_store,
            map_difficulty_store: map_diff_store,
            difficulty_store: diff_store,
        }),
        lfg: Some(BossEncounterLfgContextLikeCpp {
            lfg_dungeon_store: lfg_store,
            quest_store,
            quest_money_reward_store: None,
            quest_xp_store: None,
            max_player_level: 80,
            lfg_manager_override: Some(Arc::clone(&lfg_override)),
        }),
        guild_registry: None,
        arena_persistence: None,
    };
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(config);
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_id, enc_id);
    let snapshot = || registry.creature_text_recipients(|_| None);
    let mut dirty = Vec::new();
    let lfg_lookup = |pg: ObjectGuid| {
        let st = group_registry.member_group_state_like_cpp(pg)?;
        let grp = group_registry.get(&st.group_guid)?;
        grp.is_lfg_group_like_cpp()
            .then(|| ObjectGuid::create_group(st.group_guid))
    };
    let deliveries = hook(
        &catalogs,
        &manager,
        &snapshot,
        &lfg_lookup,
        None,
        0,
        None,
        &mut dirty,
    );
    let delivered = deliver_creature_text_packets_like_cpp(&deliveries, &registry);
    assert!(delivered >= 6);

    // Unlocked player: CriteriaUpdate(96_097) -> CriteriaUpdate(96_165) -> BossKill on instance;
    // NO wildcards (96_098 / 96_166); LfgPlayerReward on REALM channel!
    let u_inst = drain_packets(&p_unlocked.send_rx);
    assert_eq!(u_inst.len(), 3);
    assert_eq!(u_inst[0].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(
        WorldPacket::from_bytes(&u_inst[0].1).read_uint32().unwrap(),
        96_097
    );
    assert_eq!(u_inst[1].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(
        WorldPacket::from_bytes(&u_inst[1].1).read_uint32().unwrap(),
        96_165
    );
    assert_eq!(u_inst[2].0, ServerOpcodes::BossKill as u16);
    let u_realm = drain_packets(&p_unlocked.realm_send_rx);
    assert_eq!(u_realm.len(), 1);
    assert_eq!(u_realm[0].0, ServerOpcodes::LfgPlayerReward as u16);

    // Locked player: skips 97 (96_097), receives CriteriaUpdate(96_165) + BossKill; no LFG realm packet.
    let l_inst = drain_packets(&p_locked.send_rx);
    assert_eq!(l_inst.len(), 2);
    assert_eq!(l_inst[0].0, ServerOpcodes::CriteriaUpdate as u16);
    assert_eq!(
        WorldPacket::from_bytes(&l_inst[0].1).read_uint32().unwrap(),
        96_165
    );
    assert_eq!(l_inst[1].0, ServerOpcodes::BossKill as u16);
    assert!(drain_packets(&p_locked.realm_send_rx).is_empty());

    assert_eq!(
        lfg_override
            .lock()
            .unwrap()
            .get_player_state(p_unlocked.guid)
            .unwrap()
            .state,
        LfgStateLikeCpp::FinishedDungeon
    );
}

#[test]
fn p2_99_strangers_criteria_fallback_lfg_and_at_end_of_encounter() {
    use std::time::Instant;
    use wow_data::quest::QuestStore;
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp,
        LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore, SpellStore,
    };
    use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp};
    use wow_world::session::{
        BossEncounterLfgContextLikeCpp, BossEncounterPostLifecycleConfigLikeCpp,
        boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_instances::lfg_manager::LfgQueueManagerLikeCpp;
    use wow_world_instances::{
        push_pending_completed_dungeon_encounter_like_cpp,
        push_pending_ended_dungeon_encounter_like_cpp,
    };

    let (map_id, inst_id, enc_id) = (574_u16, 99_001_u32, 2026_u32);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p_solo = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9901),
        "Solo",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let mut spell_store = SpellStore::new();
    let mut attr10 = [0u32; 15];
    attr10[10] = 0x0000_2000; // SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END
    spell_store.insert_spell_misc_attributes_like_cpp(2825, attr10);
    spell_store.insert_spell_misc_attributes_like_cpp(133, [0u32; 15]);
    {
        let mut g = manager.lock().unwrap();
        let p = g
            .find_map_mut(u32::from(map_id), inst_id)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_solo.guid)
            .unwrap();
        let mk_aura = |slot, spell_id, f2| AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 2,
            caster_guid: p_solo.guid,
            slot,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: f2,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };
        p.insert_player_visible_aura_like_cpp(mk_aura(0, 50_001, 0x0000_0200)); // EndOfEncounter
        p.insert_player_visible_aura_like_cpp(mk_aura(1, 50_002, 0x0100_0000)); // EndOfDungeonEncounter
        p.insert_player_visible_aura_like_cpp(mk_aura(2, 50_003, 0)); // stays
        p.insert_player_visible_aura_like_cpp(mk_aura(4, 71_328, 0)); // LFG_SPELL_DUNGEON_COOLDOWN
        let aref = AppliedAuraRef {
            spell_id: 50_004,
            caster_guid: p_solo.guid,
            slot: 3,
            effect_mask: 1,
        };
        p.unit_mut().subsystems_mut().auras.add_applied(aref);
        p.unit_mut()
            .subsystems_mut()
            .auras
            .aura_interrupt_flags
            .insert(aref, (0, 0x0000_0200));
        p.unit_mut()
            .subsystems_mut()
            .spells
            .history
            .set_cooldown(2825, 0, 300_000);
        p.unit_mut()
            .subsystems_mut()
            .spells
            .history
            .set_cooldown(133, 0, 10_000);
    }

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 99_119,
        criteria_type: CriteriaTypeLikeCpp::CompletedLFGDungeonWithStrangers,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    let mk_lfg = |id, type_id, group_id, mid, final_encounter_id| LfgDungeonsEntry {
        id,
        name: format!("D{id}"),
        description: String::new(),
        min_level: 80,
        max_level: 80,
        type_id,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: mid,
        difficulty_id: 2,
        min_gear: 0.0,
        group_id,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id,
        count_tank: 1,
        count_healer: 1,
        count_damage: 3,
        min_count_tank: 1,
        min_count_healer: 1,
        min_count_damage: 3,
        bonus_reputation_amount: 0,
        mentor_item_level: 0,
        mentor_char_level: 0,
        flags: [0; 2],
    };
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: u32::from(map_id),
        difficulty_id: 2,
        lock_id: 0,
        reset_interval: 1,
        max_players: 5,
        flags: 0,
    }]);
    let db2 = LfgDungeonsStore::from_entries([
        mk_lfg(
            242,
            LFG_TYPE_HEROIC_LIKE_CPP,
            2,
            i16::try_from(map_id).unwrap(),
            enc_id as u16,
        ),
        mk_lfg(262, LFG_TYPE_RANDOM_LIKE_CPP, 2, -1, 0),
    ]);
    // Empty lfg_dungeon_rewards: CompletedLFGDungeonWithStrangers must STILL fire with quantity = 4!
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            [],
            [],
            &QuestStore::default(),
        )
        .store,
    );
    let mut lfg_mgr = LfgQueueManagerLikeCpp::default();
    let run_group_guid = lfg_mgr
        .start_run_for_accepted_proposal_like_cpp(
            (6 << 24) | 262,
            &[(p_solo.guid, 0x08, Some(true))],
            &lfg_store,
        )
        .unwrap();
    let group_registry = wow_social::group::GroupRegistry::new();
    let _ = group_registry.make_or_update_lfg_group_like_cpp(
        run_group_guid.counter() as u64,
        &[(p_solo.guid, 0x08)],
        2,
        lfg_store.get(242).unwrap().entry_like_cpp(),
    );
    let config = BossEncounterPostLifecycleConfigLikeCpp {
        encounter_lock: None,
        lfg: Some(BossEncounterLfgContextLikeCpp {
            lfg_dungeon_store: lfg_store,
            quest_store: Arc::new(QuestStore::default()),
            quest_money_reward_store: None,
            quest_xp_store: None,
            max_player_level: 80,
            lfg_manager_override: Some(Arc::new(Mutex::new(lfg_mgr))),
        }),
        guild_registry: None,
        arena_persistence: None,
    };
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)))
        .with_spell_store_like_cpp(Arc::new(spell_store));
    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(config);
    let mut dirty = Vec::new();
    let snapshot = || registry.creature_text_recipients(|_| None);

    // 1. P2.113: Without a canonical `GroupRegistry` LFG group (`lfg_group_for_player` -> `None`),
    //    no LFG reward or stranger credit fires (temporary P2.99 active-run fallback removed).
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_id, enc_id);
    let no_lfg = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        None,
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&no_lfg, &registry);
    let pkts_no_lfg = drain_packets(&p_solo.send_rx);
    assert_eq!(pkts_no_lfg.len(), 1);
    assert_eq!(pkts_no_lfg[0].0, ServerOpcodes::BossKill as u16);

    // 2. With canonical `GroupRegistry` LFG group lookup: clears visible `71328` aura + awards
    //    `CompletedLFGDungeonWithStrangers` (quantity = 4) + runs `AtEndOfEncounter`.
    push_pending_completed_dungeon_encounter_like_cpp(map_id, inst_id, enc_id);
    push_pending_ended_dungeon_encounter_like_cpp(map_id, inst_id);
    let lfg_lookup = |pg: ObjectGuid| {
        let m = group_registry.member_group_state_like_cpp(pg)?;
        let grp = group_registry.get(&m.group_guid)?;
        grp.is_lfg_group_like_cpp()
            .then_some(ObjectGuid::create_group(grp.group_guid))
    };
    let deliveries = hook(
        &catalogs,
        &manager,
        &snapshot,
        &lfg_lookup,
        None,
        0,
        None,
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    let pkts = drain_packets(&p_solo.send_rx);
    assert_eq!(pkts[0].0, ServerOpcodes::InstanceEncounterEnd as u16);
    assert!(pkts[0].1.is_empty());
    assert_eq!(pkts[1].0, ServerOpcodes::BossKill as u16);
    assert_eq!(pkts[2].0, ServerOpcodes::AuraUpdate as u16); // clears LFG cooldown 71328 (slot 4)
    assert_eq!(pkts[3].0, ServerOpcodes::CriteriaUpdate as u16);
    let mut cr = WorldPacket::from_bytes(&pkts[3].1);
    assert_eq!(cr.read_uint32().unwrap(), 99_119);
    assert_eq!(cr.read_uint64().unwrap(), 4); // solo => 4 strangers
    assert_eq!(pkts[4].0, ServerOpcodes::AuraUpdate as u16);
    assert_eq!(pkts[5].0, ServerOpcodes::ClearCooldowns as u16);
    let mut cc = WorldPacket::from_bytes(&pkts[5].1);
    assert_eq!(cc.read_uint32().unwrap(), 1);
    assert_eq!(cc.read_int32().unwrap(), 2825);
    assert!(!cc.read_bit().unwrap());
    assert!(drain_packets(&p_solo.realm_send_rx).is_empty());

    let g = manager.lock().unwrap();
    let p = g
        .find_map(u32::from(map_id), inst_id)
        .unwrap()
        .map()
        .get_typed_player(p_solo.guid)
        .unwrap();
    assert_eq!(
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .len(),
        1
    );
    assert!(
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .contains_key(&2)
    );
    assert!(!p.unit().subsystems().auras.has_applied(AppliedAuraRef {
        spell_id: 50_004,
        caster_guid: p_solo.guid,
        slot: 3,
        effect_mask: 1
    }));
    assert!(
        !p.unit()
            .subsystems()
            .spells
            .history
            .cooldowns
            .contains_key(&2825)
    );
    assert!(
        p.unit()
            .subsystems()
            .spells
            .history
            .cooldowns
            .contains_key(&133)
    );
}

#[test]
fn p2_102_encounter_start_end_combat_res_and_achievement_broadcast() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP, ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
        CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::{
        SmartScriptInstanceDataEventLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
    };
    use wow_world_instances::{
        InstanceScriptStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_combat_resurrections_like_cpp, instance_script_register_like_cpp,
    };

    let (map_id, inst_id) = (533_u16, 55_102_u32);
    instance_script_clear_like_cpp(map_id, inst_id);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let earner = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 5101),
        "Earner",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let near = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 5102),
        "Near",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(10.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let far = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 5103),
        "Far",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(40.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let phased = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 5104),
        "Phased",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    manager
        .lock()
        .unwrap()
        .find_map_mut(u32::from(map_id), inst_id)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(phased.guid)
        .unwrap()
        .unit_mut()
        .world_mut()
        .phase_shift_mut()
        .insert(999);
    instance_script_register_like_cpp(InstanceScriptStateLikeCpp::new_like_cpp(
        map_id,
        inst_id,
        [b'N', b'X'],
        2,
    ));

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (cid, tid, aid, flags) in [
        (71_001, 72_001, 73_001, 0),
        (
            71_002,
            72_002,
            73_002,
            ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
        ),
        (71_003, 72_003, 73_003, ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP),
    ] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: cid,
            criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
            asset: 88_102,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: tid,
            parent_id: 0,
            criteria_id: Some(cid),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(aid),
        });
        cat.insert_achievement_flags_like_cpp(aid, flags);
    }
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let snapshot = || registry.creature_text_recipients(|_| None);
    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Boss 0 -> InProgress (1): 4 players -> interval = 5_400_000 / 4 = 1_350_000 ms.
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_id,
            field: 0,
            data: 1,
            is_boss_state: true,
            guid: None,
        });
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id: inst_id,
            event_id: 88_102,
            source_guid: Some(earner.guid),
            target_guid: None,
        });
    let mut dirty = Vec::new();
    let deliv = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliv, &registry);
    let cres = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!(
        (cres.charges(), cres.timer_ms(), cres.timer_started()),
        (1, 1_350_000, true)
    );

    let earner_pkts = drain_packets(&earner.send_rx);
    let earner_earned = earner_pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::AchievementEarned as u16)
        .count();
    assert_eq!(earner_earned, 2); // normal + tracking; hidden suppressed
    let start_pkt = earner_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::InstanceEncounterStart as u16)
        .unwrap();
    let mut sr = WorldPacket::from_bytes(&start_pkt.1);
    assert_eq!(
        (
            sr.read_uint32().unwrap(),
            sr.read_uint32().unwrap(),
            sr.read_uint32().unwrap(),
            sr.read_uint32().unwrap()
        ),
        (1, 9, 1_350_000, 1_350_000)
    );
    assert!(sr.read_bit().unwrap());

    // Near same-phase gets normal AchievementEarned only (+ InstanceEncounterStart).
    let near_pkts = drain_packets(&near.send_rx);
    assert_eq!(
        near_pkts
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::AchievementEarned as u16)
            .count(),
        1
    );
    // Out-of-range and different-phase get zero AchievementEarned.
    assert_eq!(
        drain_packets(&far.send_rx)
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::AchievementEarned as u16)
            .count(),
        0
    );
    assert_eq!(
        drain_packets(&phased.send_rx)
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::AchievementEarned as u16)
            .count(),
        0
    );

    // Same-tick InProgress + Done (one-shot on boss 1) leaves combat_resurrections reset to 0.
    let mut smart2 = SmartScriptTickSummaryLikeCpp::default();
    smart2
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_id,
            field: 1,
            data: 1,
            is_boss_state: true,
            guid: None,
        });
    smart2
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_id,
            field: 1,
            data: 3,
            is_boss_state: true,
            guid: None,
        });
    let deliv2 = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart2),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliv2, &registry);
    let cres2 = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!(
        (cres2.charges(), cres2.timer_ms(), cres2.timer_started()),
        (0, 0, false)
    );
}
