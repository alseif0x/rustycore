//! Session scenarios exercising the represented quest responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::scenarios_money::s2_quest_objective_owner_drain::TRANSITION_QUEST_ID;
use super::*;
use crate::handlers::test_support::session_helpers::set_player_map_pos;
use wow_conditions::{QUEST_STATUS_COMPLETE_LIKE_CPP, QUEST_STATUS_INCOMPLETE_LIKE_CPP};

#[tokio::test]
async fn quest_giver_reward_daily_flag_is_not_auto_complete_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    let mut quest = test_quest_template(9_219);
    quest.flags = 0x0000_1000;
    session.catalogs.quests.store = Some(Arc::new(
        wow_data::quest::QuestStore::from_quests_like_cpp([quest]),
    ));
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            9_219,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id: 9_219,
                status: crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );

    qg_request_reward(
        &mut session,
        quest_giver_request_reward_packet_like_cpp(player_guid, 9_219),
    )
    .await;

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        session
            .quest_state
            .fixture_player_quest_status_like_cpp(9_219)
            .map(|quest| quest.status),
        Some(crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP)
    );
}
#[tokio::test]
async fn quest_giver_complete_daily_flag_requires_involved_source_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    let mut quest = test_quest_template(9_220);
    quest.flags = 0x0000_1000;
    session.catalogs.quests.store = Some(Arc::new(
        wow_data::quest::QuestStore::from_quests_like_cpp([quest]),
    ));
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            9_220,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id: 9_220,
                status: crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_220, true),
    )
    .await;

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        session
            .quest_state
            .fixture_player_quest_status_like_cpp(9_220)
            .map(|quest| quest.status),
        Some(crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP)
    );
}
#[tokio::test]
async fn quest_giver_complete_auto_complete_requires_player_guid_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let wrong_guid = ObjectGuid::create_player(1, 100);
    session.set_player_guid(Some(player_guid));
    let mut quest = test_quest_template(9_218);
    quest.flags = crate::handlers::quest::QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    session.catalogs.quests.store = Some(Arc::new(
        wow_data::quest::QuestStore::from_quests_like_cpp([quest]),
    ));
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            9_218,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id: 9_218,
                status: crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(wrong_guid, 9_218, true),
    )
    .await;
    assert!(send_rx.try_recv().is_err());

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_218, false),
    )
    .await;
    assert!(send_rx.try_recv().is_err());

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_218, true),
    )
    .await;
    let bytes = send_rx.try_recv().unwrap();
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(ServerOpcodes::QuestGiverOfferRewardMessage)
    );
}
#[test]
fn quest_giver_query_rewarded_nonrepeatable_complete_ender_is_not_completable_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 99);
    let source_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 778, 25);
    let position = Position::new(1.0, 2.0, 3.0, 0.0);
    session.set_player_guid(Some(player_guid));
    set_player_map_pos(&mut session, 571, position);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 0);
    adopt_live_canonical_test_player_for_interaction_like_cpp(&mut session);
    add_canonical_test_creature(
        &canonical,
        source_guid,
        778,
        position,
        wow_constants::unit::NPCFlags1::QUEST_GIVER.bits(),
    );
    let mut quest_store =
        wow_data::quest::QuestStore::from_quests_like_cpp([test_quest_template(9_204)]);
    quest_store.ender_quests.insert(778, vec![9_204]);
    session.catalogs.quests.store = Some(Arc::new(quest_store));
    assert!(
        mutate_quest_gameplay(&mut session, |quests| {
            quests.insert_status_like_cpp(
                9_204,
                crate::handlers::quest::PlayerQuestStatus {
                    quest_id: 9_204,
                    status: crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                    explored: false,
                    accept_time_secs: 0,
                    end_time_secs: 0,
                    objective_counts: Vec::new(),
                    slot: 0,
                },
            );
            quests.set_rewarded_like_cpp(9_204, true);
        })
        .is_some()
    );

    assert!(send_qg_query_quest(&mut session, source_guid, 9_204));
    let bytes = send_rx.try_recv().unwrap();
    assert_eq!(
        quest_giver_request_items_summary_like_cpp(&bytes),
        QuestGiverRequestItemsSummaryLikeCpp {
            giver_creature_id: 778,
            quest_id: 9_204,
            status_flags: 0xFD,
            auto_launched: false,
        }
    );
}
#[test]
fn quest_giver_query_unsupported_or_missing_source_sends_no_packet_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    session.set_canonical_map_manager(canonical);
    session.catalogs.quests.store = Some(Arc::new(
        wow_data::quest::QuestStore::from_quests_like_cpp([test_quest_template(9_207)]),
    ));
    let missing_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 781, 28);
    let player_guid = ObjectGuid::create_player(1, 123);

    assert!(!send_qg_query_quest(&mut session, missing_guid, 9_207));
    assert!(!send_qg_query_quest(&mut session, player_guid, 9_207));
    assert!(send_rx.try_recv().is_err());
}
// C++ anchor: /home/server/woltk-trinity-legacy/src/server/game/Entities/GameObject/GameObject.cpp:2236-2251
#[test]
fn chest_quest_id_incomplete_activates_to_quest_like_cpp() {
    let quest_id: u32 = 1_234;
    let entry: u32 = 55_001;

    // Positive: player has quest in INCOMPLETE — chest with matching chest_quest_id activates.
    let (mut session, _, _send_rx) = make_session();
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            quest_id,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id,
                status: crate::conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: vec![],
                slot: 0,
            },
        );
    let state = RepresentedGameObjectUseState {
        go_type: Some(wow_entities::GAMEOBJECT_TYPE_CHEST as u8),
        loot_state: Some(wow_entities::LootState::Ready),
        chest_loot_source: Some(wow_entities::GameObjectLootSource {
            chest_quest_id: quest_id,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(
        go_activate_to_quest(&session, entry, &state),
        "chest with INCOMPLETE quest_id must activate"
    );

    // Negative A: chest_quest_id == 0 (no quest link) — no activation.
    let (session_a, _, _) = make_session();
    let state_a = RepresentedGameObjectUseState {
        go_type: Some(wow_entities::GAMEOBJECT_TYPE_CHEST as u8),
        loot_state: Some(wow_entities::LootState::Ready),
        chest_loot_source: Some(wow_entities::GameObjectLootSource {
            chest_quest_id: 0,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(
        !go_activate_to_quest(&session_a, entry, &state_a),
        "chest_quest_id == 0 must not activate"
    );

    // Negative B: player has the quest but in COMPLETE status — no activation.
    let (mut session_b, _, _) = make_session();
    session_b
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            quest_id,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id,
                status: crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: vec![],
                slot: 0,
            },
        );
    let state_b = RepresentedGameObjectUseState {
        go_type: Some(wow_entities::GAMEOBJECT_TYPE_CHEST as u8),
        loot_state: Some(wow_entities::LootState::Ready),
        chest_loot_source: Some(wow_entities::GameObjectLootSource {
            chest_quest_id: quest_id,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(
        !go_activate_to_quest(&session_b, entry, &state_b),
        "chest with quest in COMPLETE status must not activate"
    );
}

fn quest_with_item_objective_like_cpp(id: u32) -> wow_data::quest::QuestTemplate {
    let mut quest = test_quest_template(id);
    quest.flags = crate::handlers::quest::QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    quest.objectives.push(wow_entities::QuestObjective {
        id: 1,
        quest_id: id,
        obj_type: wow_constants::quest::QUEST_OBJECTIVE_ITEM_LIKE_CPP,
        order: 0,
        storage_index: 0,
        object_id: 12_345,
        amount: 3,
        flags: 0,
        flags2: 0,
        progress_bar_weight: 0.0,
        completion_effect: None,
        description: String::new(),
    });
    quest
}

fn insert_complete_status_like_cpp(
    session: &mut crate::session::WorldSession,
    quest_id: u32,
    status: u8,
) {
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            quest_id,
            crate::handlers::quest::PlayerQuestStatus {
                quest_id,
                status,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );
}

/// C++ `HandleQuestgiverCompleteQuest`: a COMPLETE quest that still has item
/// objectives answers with `SendQuestGiverRequestItems`, not the reward offer.
#[tokio::test]
async fn quest_giver_complete_item_objective_requests_items_not_offer_reward_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    session.catalogs.quests.store =
        Some(Arc::new(wow_data::quest::QuestStore::from_quests_like_cpp(
            [quest_with_item_objective_like_cpp(9_222)],
        )));
    insert_complete_status_like_cpp(
        &mut session,
        9_222,
        crate::conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
    );

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_222, true),
    )
    .await;

    let bytes = send_rx.try_recv().unwrap();
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(ServerOpcodes::QuestGiverRequestItems)
    );
}

/// C++ `HandleQuestgiverCompleteQuest`: an incomplete item turn-in also answers
/// with `SendQuestGiverRequestItems`.
#[tokio::test]
async fn quest_giver_complete_incomplete_item_turn_in_requests_items_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    session.catalogs.quests.store =
        Some(Arc::new(wow_data::quest::QuestStore::from_quests_like_cpp(
            [quest_with_item_objective_like_cpp(9_223)],
        )));
    insert_complete_status_like_cpp(
        &mut session,
        9_223,
        crate::conditions::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
    );

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_223, true),
    )
    .await;

    let bytes = send_rx.try_recv().unwrap();
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(ServerOpcodes::QuestGiverRequestItems)
    );
}

/// C++ `HandleQuestgiverCompleteQuest` (QuestHandler.cpp:559) refuses only a
/// quest the player can neither see nor hold:
/// `!CanSeeStartQuest(quest) && GetQuestStatus(id) == QUEST_STATUS_NONE`.
/// A visible quest the player has never accepted still answers the dialog; the
/// previous `has_quest` guard required a status entry and dropped it.
#[tokio::test]
async fn quest_giver_complete_visible_quest_without_status_requests_items_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    session.catalogs.quests.store =
        Some(Arc::new(wow_data::quest::QuestStore::from_quests_like_cpp(
            [quest_with_item_objective_like_cpp(9_240)],
        )));

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_240, true),
    )
    .await;

    let bytes = send_rx
        .try_recv()
        .expect("a visible quest without a status entry still answers the dialog");
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(ServerOpcodes::QuestGiverRequestItems)
    );
}

/// The other half of the same C++ guard: a quest the player can neither see nor
/// hold is refused before any dialog is built.
#[tokio::test]
async fn quest_giver_complete_invisible_quest_without_status_sends_nothing_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    session.set_player_guid(Some(player_guid));
    let mut quest = quest_with_item_objective_like_cpp(9_241);
    // `CanSeeStartQuest` requires level + QUEST_HIGH_LEVEL_HIDE_DIFF >= min_level.
    quest.min_level = i32::from(u8::MAX);
    session.catalogs.quests.store = Some(Arc::new(
        wow_data::quest::QuestStore::from_quests_like_cpp([quest]),
    ));

    qg_complete_quest(
        &mut session,
        quest_giver_complete_packet_like_cpp(player_guid, 9_241, true),
    )
    .await;

    assert!(
        send_rx.try_recv().is_err(),
        "an invisible, unheld quest must not publish a dialog"
    );
}

async fn inline_completion_order_outcome_like_cpp(
    storing_flag: bool,
) -> (Vec<ServerOpcodes>, u8, u8, Vec<i32>) {
    const FIRST_QUEST: u32 = 13_635;
    const SECOND_QUEST: u32 = 13_636;
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 47);
    let creature_guid = test_creature_guid(135);
    let objective_type = if storing_flag {
        wow_constants::quest::QUEST_OBJECTIVE_CRITERIA_TREE_LIKE_CPP
    } else {
        wow_constants::quest::QUEST_OBJECTIVE_MONSTER_LIKE_CPP
    };
    let objective =
        |quest_id, objective_id, object_id, order, storage_index| wow_data::quest::QuestObjective {
            id: objective_id,
            quest_id,
            obj_type: objective_type,
            order,
            storage_index,
            object_id,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            completion_effect: None,
            description: String::new(),
        };
    let mut first = test_quest_template(FIRST_QUEST);
    first
        .objectives
        .push(objective(FIRST_QUEST, FIRST_QUEST * 10, 713, 0, 0));
    let mut second = test_quest_template(SECOND_QUEST);
    second
        .objectives
        .push(objective(SECOND_QUEST, SECOND_QUEST * 10, 713, 0, 0));
    second
        .objectives
        .push(objective(SECOND_QUEST, SECOND_QUEST * 10 + 1, 714, 1, 1));
    session.set_player_guid(Some(player_guid));
    session.set_quest_store(Arc::new(wow_data::quest::QuestStore::from_quests_like_cpp(
        [first, second],
    )));
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(canonical_player_transfer_test_map_store_like_cpp());
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "Tester".to_string(),
        Position::new(10.0, 0.0, 0.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    ensure_world_map(&mut session).expect("canonical inline-completion map");
    assert!(
        mutate_quest_gameplay(&mut session, |state| {
            for (quest_id, objective_counts) in [(FIRST_QUEST, vec![0]), (SECOND_QUEST, vec![0, 0])]
            {
                state.insert_status_like_cpp(
                    quest_id,
                    crate::handlers::quest::PlayerQuestStatus {
                        quest_id,
                        status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                        explored: false,
                        accept_time_secs: 0,
                        end_time_secs: 0,
                        objective_counts,
                        slot: 0,
                    },
                );
            }
        })
        .is_some(),
        "inline-completion fixture must use the canonical Player owner"
    );
    session.set_condition_store(Arc::new(
        ConditionEntriesByTypeStore::from_conditions_like_cpp([Condition {
            source_type: ConditionSourceType::SpellClickEvent,
            source_group: 713,
            source_entry: 913,
            source_id: 0,
            condition_type: ConditionType::Aura,
            condition_value1: 999_999,
            ..Condition::default()
        }]),
    ));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [wow_data::NpcSpellClickRowLikeCpp {
            npc_entry: 713,
            spell_id: 913,
            cast_flags: 0,
            user_type: wow_data::SPELL_CLICK_USER_ANY_LIKE_CPP,
        }],
        |entry| entry == 713,
        |spell| spell == 913,
    )));
    add_canonical_test_creature(
        &canonical,
        creature_guid,
        713,
        Position::new(12.0, 0.0, 0.0, 0.0),
        UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32,
    );
    session
        .core
        .client_visible_guids_like_cpp
        .insert(creature_guid);
    let _ = drain_server_opcodes(&send_rx);

    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let operation = if storing_flag {
        crate::session::quest::QuestObjectiveOperationLikeCpp::StoringFlag {
            objective_type,
            object_id: 713,
            add_count: 1,
        }
    } else {
        crate::session::quest::QuestObjectiveOperationLikeCpp::StoringValue {
            objective_type,
            object_id: 713,
            add_count: 1,
            credit_guid: creature_guid,
        }
    };
    session
        .quest_objective_operation_like_cpp(&generator, operation)
        .await;

    let state = quest_gameplay_snap(&session).expect("inline-completion quest state");
    (
        drain_server_opcodes(&send_rx),
        state.status_like_cpp(FIRST_QUEST).unwrap().status,
        state.status_like_cpp(SECOND_QUEST).unwrap().status,
        state
            .status_like_cpp(SECOND_QUEST)
            .unwrap()
            .objective_counts
            .clone(),
    )
}

#[tokio::test]
async fn quest_completion_runs_inline_before_the_next_quest_credit_like_cpp() {
    for storing_flag in [false, true] {
        let expected_credit = if storing_flag {
            ServerOpcodes::QuestUpdateAddCreditSimple
        } else {
            ServerOpcodes::QuestUpdateAddCredit
        };
        let (opcodes, first_status, second_status, second_counts) =
            inline_completion_order_outcome_like_cpp(storing_flag).await;
        assert_eq!(
            opcodes,
            vec![
                expected_credit,
                ServerOpcodes::UpdateObject,
                expected_credit,
                ServerOpcodes::UpdateObject,
            ]
        );
        assert_eq!(first_status, QUEST_STATUS_COMPLETE_LIKE_CPP);
        assert_eq!(second_status, QUEST_STATUS_INCOMPLETE_LIKE_CPP);
        assert_eq!(second_counts, vec![1, 0]);
    }
}

#[tokio::test]
async fn negative_objective_marks_default_without_immediate_persistence_like_cpp() {
    let fixture =
        crate::player::quest_persistence_test_fixture::PlayerQuestPersistencePortFixtureLikeCpp::default();
    let status_requests = Arc::clone(&fixture.status_requests);
    let (status, opcodes, save_type) =
        super::scenarios_money::s2_quest_objective_owner_drain::threshold_negative_outcome_like_cpp(
            QUEST_OBJECTIVE_MONEY_LIKE_CPP,
            0,
            false,
            Some(status_requests.clone()),
            QUEST_STATUS_COMPLETE_LIKE_CPP,
            100,
            90,
            None,
        )
        .await;

    assert_eq!(status, QUEST_STATUS_INCOMPLETE_LIKE_CPP);
    assert_eq!(
        save_type,
        Some(wow_entities::PlayerQuestStatusSaveTypeLikeCpp::Default)
    );
    assert!(
        status_requests.lock().unwrap().is_empty(),
        "objective progress must not write quest status immediately"
    );
    assert_eq!(
        opcodes
            .iter()
            .filter(|opcode| **opcode == ServerOpcodes::UpdateObject)
            .count(),
        1,
        "the state transition still refreshes interactions: {opcodes:?}"
    );
}

#[tokio::test]
async fn completion_updates_tracker_only_when_enabled_without_status_save_like_cpp() {
    for enabled in [false, true] {
        let fixture =
            crate::player::quest_persistence_test_fixture::PlayerQuestPersistencePortFixtureLikeCpp::default();
        let status_requests = Arc::clone(&fixture.status_requests);
        let tracker_requests = Arc::clone(&fixture.tracker_completion_requests);
        let (status, count, _) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
            false,
            QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            0,
            1,
            0,
            0,
            false,
            None,
            0,
            false,
            enabled,
            Some(fixture),
            None,
            false,
            false,
        )
        .await;

        assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
        assert_eq!(count, 1);
        assert!(status_requests.lock().unwrap().is_empty());
        assert_eq!(
            *tracker_requests.lock().unwrap(),
            if enabled {
                vec![(45, TRANSITION_QUEST_ID)]
            } else {
                Vec::new()
            }
        );
    }
}

#[tokio::test]
async fn completion_spell_runs_between_credit_and_quest_completion_like_cpp() {
    let (status, count, opcodes) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
        false,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        0,
        1,
        0,
        0,
        false,
        None,
        0,
        false,
        false,
        None,
        Some(50_101),
        false,
        false,
    )
    .await;

    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(count, 1);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::QuestUpdateAddCredit,
            ServerOpcodes::SpellGo,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
        ]
    );
}

#[tokio::test]
async fn storing_flag_completion_spell_runs_before_quest_completion_like_cpp() {
    let (status, count, opcodes) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
        true,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        0,
        1,
        0,
        0,
        false,
        None,
        0,
        false,
        false,
        None,
        Some(50_101),
        false,
        false,
    )
    .await;

    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(count, 1);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::QuestUpdateAddCreditSimple,
            ServerOpcodes::SpellGo,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
        ]
    );
}

async fn assert_threshold_completion_spell_like_cpp(objective_type: u8) {
    let (status, opcodes, _) =
        super::scenarios_money::s2_quest_objective_owner_drain::threshold_negative_outcome_like_cpp(
            objective_type,
            0,
            false,
            None,
            QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            0,
            100,
            Some(50_101),
        )
        .await;
    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
        ]
    );
}

#[tokio::test]
async fn money_completion_spell_runs_before_quest_completion_like_cpp() {
    assert_threshold_completion_spell_like_cpp(QUEST_OBJECTIVE_MONEY_LIKE_CPP).await;
}

#[tokio::test]
async fn currency_completion_spell_runs_before_quest_completion_like_cpp() {
    assert_threshold_completion_spell_like_cpp(QUEST_OBJECTIVE_CURRENCY_LIKE_CPP).await;
}

#[tokio::test]
async fn reputation_completion_spell_runs_before_quest_completion_like_cpp() {
    assert_threshold_completion_spell_like_cpp(QUEST_OBJECTIVE_MIN_REPUTATION_LIKE_CPP).await;
}

#[tokio::test]
async fn zone_and_area_aura_completion_effects_cast_after_final_refresh_like_cpp() {
    let (status, count, opcodes) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
        false,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        0,
        1,
        0,
        0,
        false,
        None,
        0,
        false,
        false,
        None,
        None,
        true,
        false,
    )
    .await;

    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(count, 1);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::QuestUpdateAddCredit,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellGo,
        ]
    );
}

#[tokio::test]
async fn completion_phase_shift_runs_after_final_interaction_refresh_like_cpp() {
    let (status, count, opcodes) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
        false,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        0,
        1,
        0,
        0,
        false,
        None,
        0,
        false,
        false,
        None,
        None,
        false,
        true,
    )
    .await;

    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(count, 1);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::QuestUpdateAddCredit,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::PhaseShiftChange,
            ServerOpcodes::UpdateObject,
        ]
    );
}

#[tokio::test]
async fn completion_phase_shift_precedes_zone_and_area_aura_casts_like_cpp() {
    let (status, count, opcodes) = super::scenarios_money::s2_quest_objective_owner_drain::storing_objective_transition_outcome_with_persistence_like_cpp(
        false,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        0,
        1,
        0,
        0,
        false,
        None,
        0,
        false,
        false,
        None,
        None,
        true,
        true,
    )
    .await;

    assert_eq!(status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert_eq!(count, 1);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::QuestUpdateAddCredit,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::PhaseShiftChange,
            ServerOpcodes::UpdateObject,
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellGo,
        ]
    );
}
