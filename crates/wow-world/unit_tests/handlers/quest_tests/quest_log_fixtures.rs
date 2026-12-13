//! Native QuestLog fixture ownership and Map publication helpers.

use super::*;

pub(super) fn canonical_player_quest_status_like_cpp(
    session: &WorldSession,
    quest_id: u32,
) -> Option<PlayerQuestStatus> {
    quest_gameplay_snap(&session).and_then(|quests| quests.status_like_cpp(quest_id).cloned())
}

pub(super) fn canonical_player_has_rewarded_quest_like_cpp(
    session: &WorldSession,
    quest_id: u32,
) -> bool {
    quest_gameplay_snap(&session)
        .is_some_and(|quests| quests.rewarded_quest_ids_like_cpp().contains(&quest_id))
}

fn ensure_native_quest_log_player_owner_like_cpp(session: &mut WorldSession, map_id: u16) {
    let guid = session
        .player_guid()
        .unwrap_or_else(|| wow_core::ObjectGuid::create_player(1, 42));
    session.set_player_guid(Some(guid));

    let manager = match session.core.canonical_map_manager.as_ref().cloned() {
        Some(manager) => manager,
        None => {
            let manager =
                std::sync::Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
            session.set_canonical_map_manager(std::sync::Arc::clone(&manager));
            manager
        }
    };
    let map_id = u32::from(map_id);
    let has_player = manager
        .lock()
        .expect("quest fixture Map manager lock")
        .find_map(map_id, 0)
        .is_some_and(|map| map.map().get_typed_player(guid).is_some());
    if !has_player {
        if crate::session::hub_ref(session)
            .player_name_like_cpp()
            .is_none()
        {
            set_loaded_player_name(session, "QuestLogFixture".to_owned());
        }
        let player = s12::initial_player_fixture_like_cpp(&session)
            .expect("quest fixture Player identity and position");
        manager
            .lock()
            .expect("quest fixture Map manager lock")
            .create_world_map(map_id, 0)
            .map_mut()
            .insert_map_object_record(wow_entities::MapObjectRecord::new_player(player).unwrap())
            .unwrap();
    }
    assert!(s12::adopt_player(session));
}

pub(super) fn install_native_quest_log_player_like_cpp(session: &mut WorldSession) {
    if session
        .core
        .quest_objective_access_like_cpp()
        .owner_handle_absent_like_cpp()
    {
        let existing = quest_gameplay_snap(&session).expect("unowned quest fixture state");
        let fixture_pending_share =
            pending_quest_share(&session).map(|pending| (pending.sender_guid, pending.quest_id));
        let fixture_inventory = session
            .inventory
            .resolved_player_inventory_runtime_like_cpp(crate::session::hub_ref(session))
            .expect("unowned inventory fixture state");
        let fixture_currencies = session
            .inventory
            .player_currencies_like_cpp(crate::session::hub_ref(session))
            .expect("unowned currency fixture state");
        let fixture_money = player_gold(&session);
        let fixture_inventory_slot_count = session
            .inventory
            .player_inventory_slot_count_for_test_like_cpp();
        let fixture_bank_bag_slot_count = session
            .inventory
            .player_bank_bag_slot_count_for_test_like_cpp();
        let fixture_reputation = reputation_mgr(&session).cloned_state_like_cpp();
        let fixture_map_id = session.core.player_map_id_like_cpp();
        ensure_native_quest_log_player_owner_like_cpp(session, fixture_map_id);
        assert!(
            session
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    *player.inventory_runtime_mut_like_cpp() = fixture_inventory;
                    player.install_currencies_like_cpp(fixture_currencies);
                    player.set_money(fixture_money);
                    player.set_inventory_slot_count(fixture_inventory_slot_count);
                    player.set_bank_bag_slot_count(fixture_bank_bag_slot_count);
                })
                .is_some(),
            "native quest fixture Player must retain preconfigured input state"
        );
        assert!(
            mutate_reputation_mgr(session, |manager| {
                manager.replace_state_like_cpp(fixture_reputation)
            })
            .is_some(),
            "native quest fixture Player must retain preconfigured reputation"
        );
        mutate_quest_gameplay(session, |quests| {
            quests.replace_statuses_like_cpp(
                existing.statuses_snapshot_like_cpp(),
                existing.status_authority_complete_like_cpp(),
            );
            quests.replace_rewarded_quest_ids_like_cpp(
                existing.rewarded_quest_ids_like_cpp().clone(),
            );
            quests.replace_rewarded_quest_rows_like_cpp(
                existing.rewarded_quest_rows_like_cpp().clone(),
            );
            quests.replace_daily_quest_ids_like_cpp(existing.daily_quest_ids_like_cpp().clone());
            quests.replace_weekly_quest_ids_like_cpp(existing.weekly_quest_ids_like_cpp().clone());
            quests
                .replace_monthly_quest_ids_like_cpp(existing.monthly_quest_ids_like_cpp().clone());
            quests.replace_seasonal_quests_like_cpp(
                existing.seasonal_quests_like_cpp().clone(),
                existing.seasonal_quest_changed_like_cpp(),
            );
            quests.replace_df_quest_ids_like_cpp(existing.df_quest_ids_like_cpp().clone());
            quests.set_last_daily_quest_time_secs_like_cpp(
                existing.last_daily_quest_time_secs_like_cpp(),
            );
            quests.set_pending_share_like_cpp(fixture_pending_share);
            quests.replace_objective_counts_by_quest_like_cpp(
                existing.objective_counts_by_quest_like_cpp().to_vec(),
            );
        })
        .expect("installed test Player quest owner");

        for status in existing.statuses_like_cpp().values() {
            if status.status != wow_conditions::QUEST_STATUS_NONE_LIKE_CPP
                && usize::from(status.slot) < 25
            {
                insert_player_quest_status_fixture_like_cpp(
                    session,
                    status.quest_id,
                    status.clone(),
                );
            }
        }
    }
}

pub(super) fn install_native_quest_log_bag_fixture_like_cpp(
    session: &mut WorldSession,
    bag_slot: u8,
    bag_guid: wow_core::ObjectGuid,
    bag_size: u8,
    child_item: Option<(u8, wow_core::ObjectGuid)>,
) {
    assert!(
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.store_top_level_item(bag_slot, bag_guid).unwrap();
                player
                    .register_bag_storage(bag_slot, bag_guid, bag_size)
                    .unwrap();
                if let Some((child_slot, child_guid)) = child_item {
                    player
                        .store_bag_item(bag_slot, child_slot, child_guid)
                        .unwrap();
                }
            })
            .is_some(),
        "bag placement fixture requires the canonical Player"
    );
}

fn attach_map_manager_like_cpp(session: &mut WorldSession, mut manager: wow_map::MapManager) {
    let player_guid = session.player_guid().expect("quest test Player guid");
    if !manager
        .find_map(571, 0)
        .is_some_and(|map| map.map().get_typed_player(player_guid).is_some())
    {
        let player = session
            .core
            .with_owned_player_like_cpp(|player| player.clone())
            .expect("quest fixture has an owned Player");
        manager
            .create_world_map(571, 0)
            .map_mut()
            .insert_map_object_record(wow_entities::MapObjectRecord::new_player(player).unwrap())
            .unwrap();
    }
    session.set_canonical_map_manager(std::sync::Arc::new(std::sync::Mutex::new(manager)));
    assert!(s12::adopt_player(session));
}

fn ensure_quest_log_map_player_like_cpp(session: &mut WorldSession) {
    let Some(manager) = session.core.canonical_map_manager.as_ref().cloned() else {
        attach_map_manager_like_cpp(session, wow_map::MapManager::default());
        return;
    };
    let has_player = manager.lock().ok().is_some_and(|manager| {
        manager.find_map(571, 0).is_some_and(|map| {
            map.map()
                .get_typed_player(session.player_guid().unwrap())
                .is_some()
        })
    });
    if has_player {
        return;
    }
    let player = session
        .core
        .with_owned_player_like_cpp(|player| player.clone())
        .expect("quest fixture has an owned Player");
    manager
        .lock()
        .expect("quest fixture Map manager lock")
        .create_world_map(571, 0)
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_player(player).unwrap())
        .unwrap();
    assert!(s12::adopt_player(session));
}

pub(super) fn insert_player_quest_status_fixture_like_cpp(
    session: &mut WorldSession,
    quest_id: u32,
    status: PlayerQuestStatus,
) {
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(quest_id, status.clone());
    mutate_quest_gameplay(session, |quests| {
        quests.insert_status_like_cpp(quest_id, status.clone());
    })
    .expect("test Player quest owner");

    let owner = session.core.quest_objective_access_like_cpp();
    if owner.owner_handle_absent_like_cpp() {
        return;
    }
    let slot = status.slot;
    assert_eq!(owner.set_quest_slot_like_cpp(slot, quest_id), Some(true));
    let end_time = session
        .catalogs
        .quests
        .store
        .as_ref()
        .and_then(|store| store.get(quest_id))
        .filter(|quest| quest.limit_time_secs > 0)
        .map_or(0, |_| status.end_time_secs);
    assert_eq!(
        owner.set_quest_slot_end_time_like_cpp(slot, end_time),
        Some(true)
    );
    match status.status {
        wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP => {
            assert_eq!(owner.set_quest_slot_state_like_cpp(slot, 1), Some(true));
        }
        wow_conditions::QUEST_STATUS_FAILED_LIKE_CPP => {
            assert_eq!(owner.set_quest_slot_state_like_cpp(slot, 2), Some(true));
        }
        _ => {}
    }
    for (index, count) in status.objective_counts.iter().copied().enumerate().take(24) {
        let stores_flag = session
            .catalogs
            .quests
            .store
            .as_ref()
            .and_then(|store| store.get(quest_id))
            .is_some_and(|quest| {
                quest.objectives.iter().any(|objective| {
                    objective.storage_index == index as i8 && objective.is_storing_flag_like_cpp()
                })
            });
        if stores_flag {
            if count != 0 {
                assert_eq!(
                    owner.set_quest_slot_state_like_cpp(slot, 256u32 << index),
                    Some(true)
                );
            }
        } else {
            assert_eq!(
                owner.set_quest_slot_counter_like_cpp(slot, index as u8, count as u16),
                Some(true)
            );
        }
    }
}

pub(super) fn publish_quest_log_map_values_like_cpp(session: &mut WorldSession) -> usize {
    ensure_quest_log_map_player_like_cpp(session);
    let Some(manager) = session.core.canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let Ok(mut manager) = manager.lock() else {
        return 0;
    };
    let _ = manager.update(1);
    drop(manager);
    session.send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp()
}

pub(super) fn recv_world_quest_update_count(send_rx: &flume::Receiver<Vec<u8>>) -> u32 {
    let bytes = send_rx
        .try_recv()
        .expect("world quest update response packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::WorldQuestUpdateResponse as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    pkt.read_uint32().unwrap()
}

pub(super) fn recv_push_quest_result_response(
    send_rx: &flume::Receiver<Vec<u8>>,
) -> (ObjectGuid, u8, String) {
    let bytes = send_rx
        .try_recv()
        .expect("quest push result response packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::QuestPushResult as u16
    );
    let result = read_push_quest_result_response_bytes(&bytes);
    assert!(send_rx.try_recv().is_err());
    result
}

pub(super) fn recv_push_quest_result_response_after_death_sync(
    send_rx: &flume::Receiver<Vec<u8>>,
) -> (ObjectGuid, u8, String) {
    loop {
        let bytes = send_rx
            .try_recv()
            .expect("quest push result response packet after death sync");
        let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
        if opcode == wow_constants::ServerOpcodes::QuestPushResult as u16 {
            return read_push_quest_result_response_bytes(&bytes);
        }
        assert_eq!(
            opcode,
            wow_constants::ServerOpcodes::UpdateObject as u16,
            "only UpdateObject death-state sync may precede QuestPushResult"
        );
    }
}

pub(super) fn read_push_quest_result_response_bytes(bytes: &[u8]) -> (ObjectGuid, u8, String) {
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let sender_guid = pkt.read_packed_guid().unwrap();
    let result = pkt.read_uint8().unwrap();
    let title_len = pkt.read_bits(9).unwrap() as usize;
    let quest_title = pkt.read_string(title_len).unwrap();
    assert_eq!(pkt.remaining(), 0);
    (sender_guid, result, quest_title)
}

pub(super) fn recv_quest_giver_quest_details_contains_quest_id(
    send_rx: &flume::Receiver<Vec<u8>>,
    quest_id: u32,
) {
    let bytes = send_rx
        .try_recv()
        .expect("quest giver quest details packet");
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::QuestGiverQuestDetails)
    );
    assert!(
        bytes
            .windows(4)
            .any(|window| window == quest_id.to_le_bytes())
    );
    assert!(send_rx.try_recv().is_err());
}

pub(super) fn recv_quest_giver_request_items_like_cpp(
    send_rx: &flume::Receiver<Vec<u8>>,
    quest_id: u32,
) -> (Vec<(i32, i32, u32)>, bool) {
    let bytes = send_rx
        .try_recv()
        .expect("quest giver request items packet");
    let mut pkt = wow_packet::WorldPacket::from_bytes(&bytes);
    assert_eq!(
        pkt.server_opcode(),
        Some(wow_constants::ServerOpcodes::QuestGiverRequestItems)
    );
    pkt.skip_opcode();
    let _giver_guid = pkt.read_packed_guid().expect("giver guid");
    let giver_creature_id = pkt.read_int32().expect("giver creature id");
    assert_eq!(pkt.read_int32().expect("quest id"), quest_id as i32);
    let _comp_emote_delay = pkt.read_int32().expect("comp emote delay");
    let _comp_emote_type = pkt.read_int32().expect("comp emote type");
    for _ in 0..3 {
        let _ = pkt.read_uint32().expect("quest flags");
    }
    let _suggested_party_members = pkt.read_int32().expect("suggested party members");
    let _money_to_get = pkt.read_int32().expect("money to get");
    let collect_count = pkt.read_int32().expect("collect count");
    let currency_count = pkt.read_int32().expect("currency count");
    let _status_flags = pkt.read_int32().expect("status flags");
    let mut collect = Vec::new();
    for _ in 0..collect_count {
        collect.push((
            pkt.read_int32().expect("collect object id"),
            pkt.read_int32().expect("collect amount"),
            pkt.read_uint32().expect("collect flags"),
        ));
    }
    for _ in 0..currency_count {
        let _currency_id = pkt.read_int32().expect("currency id");
        let _currency_amount = pkt.read_int32().expect("currency amount");
    }
    let auto_launched = pkt.read_bit().expect("auto launched bit");
    assert_eq!(
        pkt.read_int32().expect("repeated giver creature id"),
        giver_creature_id
    );
    assert_eq!(
        pkt.read_uint32()
            .expect("conditional completion text count"),
        0
    );
    assert!(send_rx.try_recv().is_err());
    (collect, auto_launched)
}

pub(super) fn recv_quest_giver_offer_reward_contains_quest_id(
    send_rx: &flume::Receiver<Vec<u8>>,
    quest_id: u32,
) {
    let bytes = send_rx.try_recv().expect("quest giver offer reward packet");
    assert_eq!(
        wow_packet::WorldPacket::from_bytes(&bytes).server_opcode(),
        Some(wow_constants::ServerOpcodes::QuestGiverOfferRewardMessage)
    );
    assert!(
        bytes
            .windows(4)
            .any(|window| window == quest_id.to_le_bytes())
    );
    assert!(send_rx.try_recv().is_err());
}

pub(super) fn assert_success_command_queued_like_cpp(
    sender_rx: &flume::Receiver<Vec<u8>>,
    receiver_rx: &flume::Receiver<Vec<u8>>,
    receiver_session: &mut WorldSession,
    receiver_guid: ObjectGuid,
    sender_guid: ObjectGuid,
    quest_id: u32,
) {
    assert_eq!(
        recv_push_quest_result_response(sender_rx),
        (
            receiver_guid,
            QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
            String::new()
        )
    );
    assert!(receiver_rx.try_recv().is_err());
    let commands = receiver_session.core.drain_session_commands();
    assert_eq!(commands.len(), 1);
    match &commands[0] {
        SessionCommand::SetQuestSharingInfoAndSendDetails(command) => {
            assert_eq!(command.sender_guid, sender_guid);
            assert_eq!(command.quest.id, quest_id);
        }
        other => panic!("unexpected session command: {other:?}"),
    }
}

pub(super) fn recv_status(send_rx: &flume::Receiver<Vec<u8>>) -> (ObjectGuid, u64) {
    let bytes = send_rx.try_recv().expect("quest giver status packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::QuestGiverStatus as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let guid = pkt.read_packed_guid().unwrap();
    let status = pkt.read_uint64().unwrap();
    (guid, status)
}

pub(super) fn recv_status_multiple(send_rx: &flume::Receiver<Vec<u8>>) -> Vec<(ObjectGuid, u64)> {
    let bytes = send_rx
        .try_recv()
        .expect("quest giver status multiple packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        wow_constants::ServerOpcodes::QuestGiverStatusMultiple as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let count = pkt.read_int32().unwrap();
    assert!(count >= 0);
    let mut statuses = Vec::new();
    for _ in 0..count {
        statuses.push((pkt.read_packed_guid().unwrap(), pkt.read_uint64().unwrap()));
    }
    statuses
}

pub(super) fn mark_visible(session: &mut WorldSession, guid: ObjectGuid) {
    session.core.client_visible_guids_like_cpp.insert(guid);
}

pub(super) fn mark_visible_gameobject_questgiver(session: &mut WorldSession, guid: ObjectGuid) {
    let mut state = crate::session::RepresentedGameObjectUseState::default();
    state.go_type = Some(wow_entities::GAMEOBJECT_TYPE_QUESTGIVER as u8);
    session
        .world_entities
        .insert_represented_gameobject_use_state_for_test_like_cpp(guid, state);
    mark_visible(session, guid);
}

pub(super) fn assert_confirm_accept_outcome(
    session: &WorldSession,
    receiver_guid: Option<ObjectGuid>,
    sender_guid: ObjectGuid,
    quest_id: u32,
    raw_quest_id: i32,
    reason: RepresentedQuestConfirmAcceptOutcomeReasonLikeCpp,
) {
    let success_boundary = matches!(
        reason,
        RepresentedQuestConfirmAcceptOutcomeReasonLikeCpp::AddQuestRuntimeUnrepresented
    );
    assert_eq!(
        rep_quest_confirm_accepts(&session),
        &[RepresentedQuestConfirmAcceptLikeCpp {
            receiver_guid,
            sender_guid_before_clear: sender_guid,
            quest_id,
            raw_quest_id,
            reason,
            object_accessor_unrepresented: true,
            party_runtime_unrepresented: true,
            can_add_source_item_unrepresented: false,
            can_add_source_item_result: None,
            add_quest_runtime_unrepresented: success_boundary,
            source_spell_unrepresented: false,
            represented_source_spell_id: None,
            represented_source_spell_self_casts: 0,
        }]
    );
}

pub(super) fn assert_complete_status_update_like_cpp(
    session: &WorldSession,
    quest_id: u32,
    tracking_event_auto_reward_unrepresented: bool,
) {
    let quest_slot_state_live_update_unrepresented = session
        .core
        .quest_objective_access_like_cpp()
        .owner_handle_absent_like_cpp();
    assert_eq!(
        session
            .quest_state
            .represented_quest_complete_status_updates_like_cpp(),
        &[RepresentedQuestCompleteStatusUpdateLikeCpp {
            quest_id,
            old_status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            new_status: QUEST_STATUS_COMPLETE_LIKE_CPP,
            send_quest_update_called: true,
            quest_slot_state_complete_represented: true,
            quest_slot_state_live_update_unrepresented,
            visible_gameobjects_or_spellclicks_refresh_unrepresented: true,
            spell_area_runtime_unrepresented: true,
            tracking_event_auto_reward_unrepresented,
            quest_tracker_complete_time_unrepresented: false,
            script_status_change_unrepresented: true,
        }]
    );
}

// ── SatisfyQuestDay / Week / Month tests ────────────────────────────────
// C++ Player::CanTakeQuest (Player.cpp:14093-14102) gates on
// SatisfyQuestDay && SatisfyQuestWeek && SatisfyQuestMonth. A daily/DF/weekly/
// monthly quest already on cooldown must not be re-acceptable.

// ── SatisfyQuestExclusiveGroup tests ────────────────────────────────────
