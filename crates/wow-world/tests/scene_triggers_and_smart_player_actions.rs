// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.119 integration tests:
//! 1. `CMSG_SCENE_TRIGGER_EVENT` (`0x3221`), `CMSG_SCENE_PLAYBACK_COMPLETE` (`0x321F`),
//!    `CMSG_SCENE_PLAYBACK_CANCELED` (`0x3220`), and `SmartScene` / named `SceneScript` wiring.
//! 2. Bounded SmartAI `SmartScriptPendingPlayerActionLikeCpp` (`OfferQuestDialog`, `ActivateTaxi`)
//!    drained in `boss_encounter_post_lifecycle_hook_like_cpp` without adding `SessionCommand` variants.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType};
use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_data::{
    Db2IdStore, Db2Position3, SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp,
    ScriptNameInternerLikeCpp, TaxiNetworkCatalogLikeCpp, TaxiNodesDb2Entry, TaxiNodesDb2Store,
    TaxiPathEntry, TaxiPathNodeEntry, TaxiPathNodeStore, TaxiPathStore,
};
use wow_entities::{
    MapObjectRecord, Player, SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP,
    SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::WorldSession;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, SmartScriptTickSummaryLikeCpp,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    SessionHubHostLikeCpp, SessionState, global_scene_script_registry_like_cpp,
};
use wow_world_creature::{
    SmartScriptPendingPlayerActionLikeCpp, deliver_creature_text_packets_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {opcode:?} must be registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn scene_trigger_complete_and_cancel_dispatch_smart_scene_and_enforce_flags() {
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        119_001,
        "SceneTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let p_guid = ObjectGuid::create_player(1, 119_001);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().set_active(true);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(p_guid).unwrap()
    };
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(p_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);

    let mut interner = ScriptNameInternerLikeCpp::new();
    let loaded = SceneTemplateStoreLikeCpp::from_rows_like_cpp(
        [
            SceneTemplateRowLikeCpp {
                scene_id: 1_191,
                flags: SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP,
                script_package_id: 9_191,
                encrypted: 0,
                script_name: "SmartScene".to_string(),
            },
            SceneTemplateRowLikeCpp {
                scene_id: 1_192,
                flags: SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP,
                script_package_id: 9_192,
                encrypted: 0,
                script_name: "SmartScene".to_string(),
            },
        ],
        &mut interner,
    );
    let smart_script_id = loaded
        .store
        .get_scene_template_like_cpp(1_191)
        .unwrap()
        .script_id
        .0;
    session.set_script_name_interner(Arc::new(interner));
    wow_world::install_scene_stores_like_cpp(
        &mut session,
        Arc::new(loaded.store),
        Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [9_191, 9_192])),
    );

    let mk_row = |scene_id: i64, id: u32, ev: u8, ev_str: &str, act: u8, p1: u32| {
        SmartScriptHolder::from_raw_columns(
            scene_id,
            SmartScriptType::Scene as u8,
            id,
            0,
            Vec::new(),
            ev,
            0,
            100,
            0,
            [0; 5],
            ev_str.to_string(),
            act,
            [p1, 0, 0, 0, 0, 0, 0],
            7,
            [0; 4],
            0.0,
            0.0,
            0.0,
            0.0,
        )
        .unwrap()
    };
    let prev_store = global_scene_script_registry_like_cpp().smart_scripts_like_cpp();
    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(Some(Arc::new(
        SmartScriptStore::from_rows(vec![
            mk_row(
                1_191,
                0,
                SmartEventType::SceneTrigger as u8,
                "FIRE",
                wow_ai::SmartActionType::Sound as u8,
                88_001,
            ),
            mk_row(
                1_191,
                1,
                SmartEventType::SceneComplete as u8,
                "",
                wow_ai::SmartActionType::PlayMovie as u8,
                88_002,
            ),
            mk_row(
                1_192,
                0,
                SmartEventType::SceneCancel as u8,
                "",
                wow_ai::SmartActionType::Sound as u8,
                88_003,
            ),
        ]),
    )));

    let (inst_1, inst_2) = {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_guid)
            .unwrap();
        let i1 = p.gameplay_state_mut().scenes.allocate_template_like_cpp(
            1_191,
            SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP,
            9_191,
            false,
            smart_script_id,
        );
        let i2 = p.gameplay_state_mut().scenes.allocate_template_like_cpp(
            1_192,
            SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP,
            9_192,
            false,
            smart_script_id,
        );
        (i1, i2)
    };
    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. Inactive scene trigger is ignored (`SceneMgr::OnSceneTrigger`: `!HasScene` returns early).
    let mut bad_trig = WorldPacket::new_empty();
    bad_trig.write_bits(4, 6);
    bad_trig.flush_bits();
    bad_trig.write_uint32(999);
    bad_trig.write_string("FIRE");
    bad_trig.reset_read();
    dispatch_client_packet(
        &mut session,
        &handler_catalogs,
        ClientOpcodes::SceneTriggerEvent,
        bad_trig,
    )
    .await;
    assert!(drain_opcodes(&send_rx).is_empty());

    // 2. Active scene trigger with matching string fires `SmartScene` `PlaySound`.
    let mut good_trig = WorldPacket::new_empty();
    good_trig.write_bits(4, 6);
    good_trig.flush_bits();
    good_trig.write_uint32(inst_1);
    good_trig.write_string("FIRE");
    good_trig.reset_read();
    dispatch_client_packet(
        &mut session,
        &handler_catalogs,
        ClientOpcodes::SceneTriggerEvent,
        good_trig,
    )
    .await;
    assert_eq!(
        drain_opcodes(&send_rx)
            .into_iter()
            .map(|(op, _)| op)
            .collect::<Vec<_>>(),
        vec![ServerOpcodes::PlaySound as u16]
    );

    // 3. `NotCancelable` scene rejects `CMSG_SCENE_PLAYBACK_CANCELED` (neither removed nor scripted).
    let mut cancel_pkt = WorldPacket::new_empty();
    cancel_pkt.write_uint32(inst_2);
    cancel_pkt.reset_read();
    dispatch_client_packet(
        &mut session,
        &handler_catalogs,
        ClientOpcodes::ScenePlaybackCanceled,
        cancel_pkt,
    )
    .await;
    assert!(drain_opcodes(&send_rx).is_empty());
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p_guid)
            .unwrap()
            .gameplay_state()
            .scenes
            .has_scene_like_cpp(inst_2)
    );

    // 4. `CMSG_SCENE_PLAYBACK_COMPLETE` on `FadeToBlackscreenOnComplete` runs `OnSceneComplete`
    //    (`TriggerMovie`) strictly BEFORE `SMSG_CANCEL_SCENE` (`SceneMgr.cpp:156-160`).
    let mut comp_pkt = WorldPacket::new_empty();
    comp_pkt.write_uint32(inst_1);
    comp_pkt.reset_read();
    dispatch_client_packet(
        &mut session,
        &handler_catalogs,
        ClientOpcodes::ScenePlaybackComplete,
        comp_pkt,
    )
    .await;
    assert_eq!(
        drain_opcodes(&send_rx)
            .into_iter()
            .map(|(op, _)| op)
            .collect::<Vec<_>>(),
        vec![
            ServerOpcodes::TriggerMovie as u16,
            ServerOpcodes::CancelScene as u16,
        ]
    );

    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(prev_store);
}

#[test]
fn smart_pending_player_actions_deliver_quest_details_and_activate_taxi_without_session_command() {
    let map_id = 0_u16;
    let p_guid = ObjectGuid::create_player(1, 119_201);
    let giver_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 4_200, 119_201);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), 0)
            .unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(p_guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        p_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "SmartHero",
                119_201,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id: 0,
                position: Position::new(0.0, 0.0, 0.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let quest = QuestTemplate {
        id: 9_119,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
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
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: "SmartAI Quest".to_string(),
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
    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![quest]));

    let nodes_store = TaxiNodesDb2Store::from_entries([
        TaxiNodesDb2Entry {
            id: 1,
            name: "Start".to_string(),
            pos: Db2Position3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 0,
            flags: 1,
            facing: 0.0,
            mount_creature_id: [0, 0],
        },
        TaxiNodesDb2Entry {
            id: 2,
            name: "End".to_string(),
            pos: Db2Position3 {
                x: 100.0,
                y: 0.0,
                z: 10.0,
            },
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 1,
            flags: 1,
            facing: 0.0,
            mount_creature_id: [0, 0],
        },
    ]);
    let path_store = TaxiPathStore::from_entries([TaxiPathEntry {
        id: 777,
        from_taxi_node: 1,
        to_taxi_node: 2,
        cost: 0,
    }]);
    let path_node_store = TaxiPathNodeStore::from_entries([
        TaxiPathNodeEntry {
            id: 1,
            loc: Db2Position3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            path_id: 777,
            node_index: 0,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 2,
            loc: Db2Position3 {
                x: 100.0,
                y: 0.0,
                z: 10.0,
            },
            path_id: 777,
            node_index: 1,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
    ]);
    let taxi_catalog = Arc::new(TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(
        &nodes_store,
        &path_store,
        &path_node_store,
    ));

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_quest_store_like_cpp(quest_store)
        .with_taxi_network_catalog_like_cpp(taxi_catalog);
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .pending_player_actions
        .push(SmartScriptPendingPlayerActionLikeCpp::OfferQuestDialog {
            player_guid: p_guid,
            quest_id: 9_119,
            giver_guid,
        });
    smart
        .pending_player_actions
        .push(SmartScriptPendingPlayerActionLikeCpp::ActivateTaxi {
            player_guid: p_guid,
            taxi_path_id: 777,
        });

    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    let ops: Vec<u16> = drain_opcodes(&send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(ops.contains(&(ServerOpcodes::QuestGiverQuestDetails as u16)));
    assert!(ops.contains(&(ServerOpcodes::UpdateObject as u16)));
    assert!(ops.contains(&(ServerOpcodes::OnMonsterMove as u16)));
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p_guid)
            .unwrap()
            .gameplay_state()
            .taxi
            .is_in_flight_like_cpp()
    );
}
